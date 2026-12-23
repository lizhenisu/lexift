using namespace Lexift.Appearance
using namespace Lexift.Installation

function Start-ReplaySource {
    # The immutable Cargo example may have an additional build hard link.
    # Lease only this fixed binary, like the scrolling probe. User profiles
    # and saved outputs always keep the strict single-link check.
    $binary=[IO.Path]::GetFullPath((Join-Path $root 'target/platform-check/release/examples/freeze.exe'))
    Assert-OcrPath ([IO.Path]::GetDirectoryName($binary)) (Join-Path $root 'target/platform-check') -Directory
    if ([IO.File]::GetAttributes($binary) -band [IO.FileAttributes]::ReparsePoint){throw 'unexpected freeze binary'}
    $lease=[IO.File]::Open($binary,'Open','Read','Read')
    $leases.Add($lease)
    $digest=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($lease))
    $script:desktopSource=Start-OcrSource -Dpi $scale -Selectable:($Case -eq 'replay-shapes')
    if ($desktopSource.Process.MainModule.FileName -ine $binary -or
        (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash -cne $digest){throw 'source identity changed'}
    Write-Record 'checks.jsonl' @{test="$scale-shaped-source";sha256=$digest;displays=2}
}

function Open-ShapeSource {
    Set-OcrSourceForeground $desktopSource -Dpi $scale
    foreach ($card in $desktopSource.Displays) {
        $window=[IntPtr]$card.Hwnd
        $bounds=[Desktop]::Client($desktopSource.Pid,$window)
        [Desktop]::EnsureClear($desktopSource.Pid,$window,$bounds)
    }
    Open-Screen $scale
}

function New-ReplayMask {
    $w=$pair.main
    $hw=$w
    $card=$desktopSource.Current
    Invoke-Control $w "capture-$shape"
    [void](Wait-Controls $w @("capture-$shape") @("capture-$shape"))
    if ($shape -ceq 'freehand'){
        Trace-Box $w 240 236 290 205
    }else{
        # Select the verified fixture's entire window before cutting a hole.
        # The screen contents are supplied exclusively by this source pair.
        [Desktop]::Click($app.Id,$w,($card.X+733),($card.Y+280))
    }
    $initial=Get-SelectionExtent $w
    if ($shape -ceq 'windows' -and
        ($initial[0] -ne $card.Width -or $initial[1] -ne $card.Height)){
        throw 'window selection did not target the fixture'
    }
    foreach($operation in 'remove','add'){
        Invoke-Control $w "capture-$operation"
        # The toolbar is intentionally retired here. Query its replacement
        # under the same foreground HWND if the first UIA walk is interrupted.
        Wait-Style 'anno-copy' -Gone
        if ($shape -ceq 'freehand'){
            if ($operation -ceq 'remove'){Trace-Box $w 300 280 90 98}
            else{Trace-Box $w 572 271 82 104}
        }elseif ($operation -ceq 'remove'){
            [Desktop]::Drag($app.Id,$w,($card.X+729),($card.Y+231),119,89)
        }else{
            [Desktop]::Drag($app.Id,$w,($card.X+765),($card.Y+258),35,25)
        }
        $extent=Get-SelectionExtent $w
        if ($extent[1] -ne $initial[1] -or
            (($operation -ceq 'remove' -or $shape -ceq 'windows') -and $extent[0] -ne $initial[0])){
            throw 'unexpected selection extent'
        }
    }
    if ($shape -ceq 'freehand' -and
        ($extent[0] -lt 400 -or $extent[0] -gt 424 -or [Math]::Abs($extent[1]-205) -gt 12)){
        throw 'unexpected freehand extent'
    }
    return $extent
}

function Save-ReplayMask([ValidateSet('original','live','frozen')][string]$Step,[string]$Color) {
    $script:stage="$scale-$shape-$Step"
    Assert-OcrProfile
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' $extent[0] $extent[1]
    try {
        $fill=[Drawing.ColorTranslator]::FromHtml($Color).ToArgb()
        if ($shape -ceq 'freehand'){
            if ($image.GetPixel(100,90).A -or $image.GetPixel(315,91).A -or
                $image.GetPixel(32,99).ToArgb() -ne $fill -or $image.GetPixel(360,78).ToArgb() -ne $fill){
                throw 'freehand island, hole or frame mismatch'
            }
        }else{
            if ($image.GetPixel(730,233).A -or $image.GetPixel(839,302).A -or
                $image.GetPixel(728,231).ToArgb() -ne $fill -or $image.GetPixel(780,271).ToArgb() -ne $fill){
                throw 'window island, hole or frame mismatch'
            }
        }
    } finally {$image.Dispose()}
    $digest=[Native]::Hash((Join-Path $directory 'capture-copy.png'))
    Write-Record 'checks.jsonl' @{test=$stage;extent=$extent;palette=$Color;output=$digest;island=$true;hole=$true}
    return $digest
}

function Test-ReplayShapes {
    $binary=Join-Path $root 'target/platform-check/release/examples/freeze.exe'
    Assert-OcrProfile
    if ($desktopSource.Process.MainModule.FileName -ine $binary){throw 'unexpected source process'}
    foreach ($card in $desktopSource.Displays) {
        $client=[Desktop]::Client($desktopSource.Pid,[IntPtr]$card.Hwnd)
        if ($client.Left -ne $card.X -or $client.Top -ne $card.Y -or
            $client.Width -ne $card.Width -or $client.Height -ne $card.Height -or
            $client.Width -lt 1860 -or $client.Height -lt 1080 -or
            $card.TextRect.X-$card.X -le 670 -or $card.TextRect.Y-$card.Y -le 321 -or
            $client.Width*$client.Height -gt 4194304){throw 'unsupported test screen'}
    }
    foreach ($shape in 'freehand','windows') {
        $script:stage="$scale-$shape-outline"
        Set-SourcePalette 0
        $pair=Open-ShapeSource
        $initialColor=$desktopSource.Current.Color
        $extent=New-ReplayMask
        $dimensions="$($extent[0]) × $($extent[1])"
        $original=Save-ReplayMask 'original' $initialColor
        $script:stage="$scale-$shape-recall"
        Set-SourcePalette 1
        $pair=Open-ShapeSource
        Invoke-ReplayKey 82 $dimensions
        $changed=Save-ReplayMask 'live' $desktopSource.Current.Color
        if ($original -ceq $changed){throw 'region replay did not use the new screen'}
        $script:stage="$scale-$shape-frames"
        $pair=Open-ShapeSource
        # Equal geometry can be deduplicated, but the two frozen screens
        # must still be distinct. Go past the live-color frame to the first.
        Invoke-ReplayKey 188 $dimensions
        [Threading.Thread]::Sleep(165)
        Invoke-ReplayKey 188 $dimensions
        [Threading.Thread]::Sleep(165)
        $recovered=Save-ReplayMask 'frozen' $initialColor
        if ($recovered -cne $original){throw 'original frozen frame or coverage changed'}
    }
}

using namespace Lexift.Appearance
using namespace Lexift.Installation

# Seed only a new test profile. The position is derived from the verified
# synthetic monitor rectangle, never from a user's previous selection.
function Initialize-StylePresets {
    Assert-OcrProfile
    $card=$desktopSource.Current
    if (!$card -or $card.Dpi -ne $scale -or
        ![Lexift.Appearance.Desktop]::Owned($desktopSource.Pid,[IntPtr]$card.Hwnd)){
        throw 'missing controlled display'
    }
    $script:presetsFile=Join-Path $directory 'capture-parameters.toml'
    $file=[IO.File]::Open($presetsFile,'CreateNew','Write','None')
    try {
        $file.Write([Text.Encoding]::UTF8.GetBytes(@"
version = 1
last_id = 1
[[entries]]
id = 1
title = "Example"
description = "Test"
[entries.parameters]
size = [310, 143]
position = { x = $($card.X+252), y = $($card.Y+171) }
fixed_size = true
fixed_position = true
locked = true
delay_ms = 3000
"@))
    }finally{$file.Dispose()}
    Assert-OcrPath $presetsFile $directory
    $script:presetHash=[Lexift.Installation.Native]::Hash($presetsFile)
}

function Select-GeometryExample([IntPtr]$Window,[bool]$NewCapture) {
    [void](Wait-Controls $Window @('capture-form-presets','capture-form-apply','capture-form-lock'))
    Invoke-Control $Window 'capture-form-presets'
    [Threading.Thread]::Sleep(110)
    Send-Key $Window 40
    Send-Key $Window 13
    [Threading.Thread]::Sleep(125)
    $tree=Wait-Controls $Window @('capture-form-lock','capture-fixed-size','capture-fixed-position','capture-form-apply')
    if ($tree.ContainsKey('capture-delay') -ne $NewCapture -or
        !$tree['capture-form-apply'].enabled -or $tree['capture-form-lock'].selected -ne $true){
        throw 'saved parameter choice did not preserve its lock or sheet mode'
    }
    if ([IO.Path]::Exists((Join-Path $directory 'custom-capture.toml')) -or
        [IO.Path]::Exists((Join-Path $directory 'capture-copy.png'))){throw 'preset applied before confirmation'}
}

function Test-GeometryPresets {
    $customTitle=if ($Language -eq 'zh'){'Lexift Next · 自定义截图'}else{'Lexift Next · Custom screenshot'}
    $adjustTitle=if ($Language -eq 'zh'){'Lexift Next · 调整选区'}else{'Lexift Next · Adjust selection'}
    $script:stage="$scale-preset-selection"
    $pair=Open-Screen $scale
    Select-Block $pair 338 232 360 184
    foreach ($commit in $false,$true){
        Invoke-Control $pair.main 'capture-size'
        $sheet=Wait-Window $adjustTitle
        Select-GeometryExample $sheet $false
        if (!$commit){
            Save-Client $sheet "$scale-preset-selection-choice" | Out-Null
            Invoke-Control $sheet 'capture-form-cancel'
            Wait-Window $adjustTitle -Closed
            Wait-Switch $pair '360 × 184'
        }else{
            $timer=[Diagnostics.Stopwatch]::StartNew()
            Invoke-Control $sheet 'capture-form-apply'
            Wait-Window $adjustTitle -Closed
            Wait-Switch $pair '310 × 143'
            $elapsed=$timer.ElapsedMilliseconds
            if ($elapsed -ge 2800 -or [Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero){
                throw 'selection sheet incorrectly applied the delay'
            }
            Write-Record 'checks.jsonl' @{test=$stage;cancelled_unchanged=$true;applied_ms=$elapsed;locked=$true}
        }
    }
    Send-Key $pair.main 27
    Wait-RegionClosed $pair
    $script:stage="$scale-preset-custom"
    $form=Open-CaptureForm $scale
    Select-GeometryExample $form $true
    Save-Client $form "$scale-preset-custom-choice"|Out-Null
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Invoke-Control $form 'capture-form-apply'
    Wait-Window $customTitle -Closed
    $config=Join-Path $directory 'custom-capture.toml'
    Assert-OcrPath $config $directory
    $saved=[IO.File]::ReadAllText($config)
    foreach ($expected in 'fixed_size = true','fixed_position = true','locked = true','delay_ms = 3000',
        "x = $($desktopSource.Current.X+252)","y = $($desktopSource.Current.Y+171)"){
        if (!$saved.Contains($expected)){throw 'custom preset did not preserve all fields'}
    }
    do {
        $clock=[Desktop]::Find($app.Id,'Lexift Next')
        if ($timer.ElapsedMilliseconds -gt 1800){throw 'missing requested countdown'}
        [Threading.Thread]::Sleep(14)
    }while($clock -eq [IntPtr]::Zero)
    [void](Wait-Controls $clock @('capture-clock','capture-stop-delay'))
    if ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'clock activated'}
    Set-SourcePalette 1
    while ($timer.ElapsedMilliseconds -lt 2915){
        if ($app.HasExited -or $desktopSource.Process.HasExited -or
            [Desktop]::Find($app.Id,$overlayTitle) -ne [IntPtr]::Zero -or
            [Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'early or unsafe capture'}
        [Threading.Thread]::Sleep(33)
    }
    $pair=Wait-Region $scale ([Diagnostics.Stopwatch]::StartNew())
    $elapsed=$timer.ElapsedMilliseconds
    if ($elapsed -lt 3000){throw 'delay elapsed early'}
    Wait-Switch $pair '310 × 143'
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 310 143
    try {Assert-Frame $image $desktopSource.Current.Color} finally {$image.Dispose()}
    if ([Lexift.Installation.Native]::Hash($presetsFile) -cne $presetHash){throw 'preset mutated by application'}
    Write-Record 'checks.jsonl' @{test=$stage;delay_ms=3000;visible_ms=$elapsed;locked=$true;preview_pixels=44330}
}

using namespace Lexift.Appearance
using namespace Lexift.Installation

# Run in a fresh profile. The application publishes settings during startup,
# so restart after creating the sample. Never replace an existing document.
function Get-PresetSeed {
    $text=[Text.StringBuilder]::new()
    [void]$text.AppendLine('version = 1').AppendLine('last_id = 100')
    foreach($i in 1..100){
        $fixed=if($i -eq 1){'false'}else{'true'}
        $size=switch ($i){2{'200, 120'} 3{'10000, 5000'} default{"$($i+320), 240"}}
        [void]$text.AppendLine(@"
[[entries]]
id = $i
title = "Preset $i"
description = "Generated sample"
[entries.parameters]
size = [$size]
position = { x = -40, y = 8 }
fixed_size = $fixed
fixed_position = true
locked = true
delay_ms = 10000
"@)
    }
    return $text.ToString()
}

function New-PresetSample {
    Confirm-OutputProfile
    $path=Join-Path $directory 'capture-parameters.toml'
    if ([IO.Path]::Exists($path)){throw 'test profile already contains presets'}
    $file=[IO.File]::Open($path,'CreateNew','Write','None')
    try {
        $bytes=[Text.Encoding]::UTF8.GetBytes((Get-PresetSeed))
        $file.Write($bytes,0,$bytes.Length)
    } finally {$file.Dispose()}
    if (![Lexift.Installation.Native]::Inspect($path,$false)){throw 'preset document unavailable'}
    return $path
}

function Test-PresetCapacity {
    $scenario='capacity'
    $script:stage="$tag/$scenario/seed"
    $path=New-PresetSample
    $seed=[Lexift.Installation.Native]::Hash($path)
    Restart-OutputProfile
    Open-Preview
    Invoke-Preview 'picture-save-sizes'
    Send-Key $dialog 40
    Send-Key $dialog 13
    # A position-only entry must not be offered by the save dialog.
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    Invoke-Preview 'picture-save-manage'
    $manager=Wait-Window $managerTitle
    [void](Wait-Preview 'preset-new' $manager -Disabled)
    [void](Wait-Preview 'preset-duplicate' $manager -Disabled)
    [Lexift.Appearance.Desktop]::Place($app.Id,$manager,$display,548,452)
    Save-PictureFrame $manager 'preset-capacity'
    $compact=Wait-Preview 'preset-delay' $manager
    if ($compact['preset-row-1'].toggle -cne 'On' -or $compact['preset-row-2'].toggle -cne 'Off'){
        throw 'selected preset not exposed'
    }
    if ($compact['preset-delay'].bounds.Bottom -gt $compact['preset-save'].bounds.Top-8){
        throw 'delay clipped by compact footer'
    }
    Set-PreviewInput 'preset-name' 'preset 2' $manager
    Invoke-Preview 'preset-save' $manager
    [void](Wait-Preview 'preset-error' $manager -Name $(if($zh){'名称已被占用，请换一个名称。'}else{'This name is already in use.'}))
    if ([Lexift.Installation.Native]::Hash($path) -cne $seed){throw 'duplicate name changed storage'}
    [Lexift.Appearance.Desktop]::Place($app.Id,$manager,$display,682,560)
    Set-PreviewInput 'preset-name' 'Updated' $manager
    Set-PreviewInput 'preset-x' '－１８０' $manager
    $lock=[IO.File]::Open($path,'Open','Read','Read')
    try {
        Invoke-Preview 'preset-save' $manager
        [void](Wait-Preview 'preset-error' $manager -Name $(if($zh){'未能保存预设，请重试。'}else{"Couldn’t save the presets. Try again."}))
        if ([Lexift.Installation.Native]::Hash($path) -cne $seed){throw 'locked store changed'}
        Save-PictureFrame $manager 'preset-write-failed'
    }finally{$lock.Dispose()}
    Invoke-Preview 'preset-save' $manager
    [void](Wait-Preview 'preset-row-1' $manager -Name 'Updated · X -180 · Y 8')
    [void](Wait-Preview 'preset-save' $manager -Disabled)
    if ([Lexift.Installation.Native]::Hash($path) -ceq $seed){throw 'valid rename was lost'}
    Invoke-Preview 'preset-delete' $manager
    Invoke-Preview 'preset-accept' $manager
    [void](Wait-Preview 'preset-duplicate' $manager -Enabled)
    Invoke-Preview 'preset-duplicate' $manager
    [void](Wait-Preview 'preset-row-101' $manager)
    [void](Wait-Preview 'preset-new' $manager -Disabled)
    [void](Wait-Preview 'preset-duplicate' $manager -Disabled)
    Save-PictureFrame $manager 'preset-replaced'
    $after=Wait-Preview 'preset-row-101' $manager
    if ($after['preset-row-101'].toggle -cne 'On'){throw 'new preset selection not exposed'}
    if ($after['preset-row-101'].bounds.Bottom -gt $after['preset-reset'].bounds.Top-4){
        throw 'duplicate row scrolled behind reset'
    }
    Invoke-Preview 'preset-finish' $manager
    [void](Wait-Window $saveTitle)
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    Send-Key $dialog 27
    Wait-Editor
    Confirm-OutputProfile
    if (![Lexift.Installation.Native]::Inspect($path,$false)){throw 'missing document'}
    $stored=python -I -B $proof --capacity $identity |ConvertFrom-Json
    if ($LASTEXITCODE -or $stored.last_id -ne 101 -or $stored.count -ne 100) {
        throw 'stale identity or invalid capacity'
    }
    Restart-OutputProfile
    Open-Preview
    Invoke-Preview 'picture-save-manage'
    $manager=Wait-Window $managerTitle
    [void](Wait-Preview 'preset-row-2' $manager)
    [void](Wait-Preview 'preset-new' $manager -Disabled)
    Invoke-Preview 'preset-finish' $manager
    [void](Wait-Window $saveTitle)
    Send-Key $dialog 27
    Wait-Editor
    Write-Record 'checks.jsonl' @{
        test="$tag/$scenario";limit=100;new_id=101;locked_recovery=$true;position_only_filtered=$true;restart=$true
        delay_gap=($compact['preset-save'].bounds.Top-$compact['preset-delay'].bounds.Bottom)
        last_gap=($after['preset-reset'].bounds.Top-$after['preset-row-101'].bounds.Bottom)
    }
}

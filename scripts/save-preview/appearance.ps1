using namespace Lexift.Appearance

function Assert-PrimaryColor([IntPtr]$Window,[string]$Id){
    $script:stage="$tag/appearance/$Id"
    $palette=@{
        lavender=@('7154BF','BCA6FF');lake=@('1668AC','82C3FF');teal=@('00796B','59D4BE')
        amber=@('AE5612','FFB26C');rose=@('B53B6B','FF96BA');graphite=@('555965','BFC3D0')
    }
    [Threading.Thread]::Sleep(255)
    $target=(Wait-Preview $Id $Window -Enabled)[$Id]
    $bounds=[Lexift.Appearance.Desktop]::Client($app.Id,$Window)
    if ([Lexift.Appearance.Desktop]::GetDpiForWindow($Window) -ne $dpiValue){throw 'unexpected monitor'}
    $sample=Save-Client $Window "$tag-$Id"
    $colorCounts=@()
    $x=[int][Math]::Ceiling($target.bounds.Left-$bounds.Left)
    $y=[int][Math]::Ceiling($target.bounds.Top-$bounds.Top)
    $w=[int][Math]::Floor($target.bounds.Width)-1
    $h=[int][Math]::Floor($target.bounds.Height)-1
    if ($x -lt 0 -or $y -lt 0 -or $w -lt 20 -or $h -lt 20 -or
        $x+$w -gt $bounds.Width -or $y+$h -gt $bounds.Height){throw 'primary button clipped'}
    foreach($hex in $palette[$accent]){
        $colorCounts+=$sample.CountRegion($hex,4,$x,$y,$w,$h)
    }
    $choice=if($colorCounts[1] -gt $colorCounts[0]){1}else{0}
    $actual=if ($choice){'dark'}else{'light'}
    $count=$colorCounts[$choice]
    Write-Record 'checks.jsonl' @{
        test=$stage;actual=$actual;accent=$accent;matched=$count;total=$w*$h
        client_width=$bounds.Width;client_height=$bounds.Height
    }
    if (($theme -ne 'system' -and $theme -ne $actual) -or $count -lt $w*$h*0.42){
        throw 'primary color mismatch'
    }
    return $actual
}

function Test-PreviewAppearance {
    $scenario='appearance'
    Open-Preview
    if ($dpiValue -eq 96){
        [Lexift.Appearance.Desktop]::Place($app.Id,$dialog,$display,610,440)
    }
    Assert-PreviewFields
    $mode=Assert-PrimaryColor $dialog 'picture-save-submit'
    Invoke-Preview 'picture-save-add-preset'
    $manager=Wait-Window $managerTitle
    if ($dpiValue -eq 96){
        [Lexift.Appearance.Desktop]::Place($app.Id,$manager,$display,548,452)
    }
    Set-PreviewInput 'preset-name' $(if ($zh){'笔记插图'}else{'Notebook'}) $manager
    if ((Assert-PrimaryColor $manager 'preset-save') -ne $mode){throw 'manager and parent themes disagree'}
    Invoke-Preview 'preset-save' $manager
    [void](Wait-Preview 'preset-row-1' $manager)
    Invoke-Preview 'preset-finish' $manager
    if ((Wait-Window $saveTitle) -ne $dialog){throw 'original preview was replaced'}
    [void](Wait-Preview 'picture-save-submit' -Enabled)
    Send-Key $dialog 27
    Wait-Editor
    if ([IO.Path]::Exists((Join-Path $directory 'output.png'))){throw 'theme review wrote an image'}
}

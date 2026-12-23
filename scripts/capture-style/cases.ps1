using namespace Lexift.Appearance

function Assert-StyleStatus([string]$Id,[string]$Toggle,[string]$Expand){
    $control=Wait-Style $Id
    Write-Record 'semantics.jsonl' @{test=$stage;id=$Id;toggled=$control.toggle;expanded=$control.expand}
    if (($Toggle -and $control.toggle -cne $Toggle) -or ($Expand -and $control.expand -cne $Expand)){
        throw 'style accessibility mismatch'
    }
}

function Test-StyleSemantics {
    $scenario='accessibility'
    Open-Style
    Assert-StyleStatus 'style-lock' 'Off' ''
    Invoke-Style 'style-lock'
    Assert-StyleStatus 'style-lock' 'On' ''
    Invoke-Style 'style-lock'
    Assert-StyleStatus 'style-lock' 'Off' ''
    Assert-StyleStatus 'style-toggle' 'Off' 'Collapsed'
    Assert-StyleStatus 'style-radius' '' 'Collapsed'
    Invoke-Style 'style-radius'
    [void](Wait-Style 'style-level')
    Assert-StyleStatus 'style-radius' '' 'Expanded'
    Send-Key $hw 27
    [void](Wait-Style 'anno-save')
    Assert-StyleStatus 'style-radius' '' 'Collapsed'
    Invoke-Style 'style-toggle'
    [void](Wait-Style 'style-auto')
    Assert-StyleStatus 'style-toggle' 'On' 'Expanded'
    Assert-StyleStatus 'style-shadow' 'On' ''
    Assert-StyleStatus 'style-border' 'Off' ''
    Invoke-Style 'style-border'
    Assert-StyleStatus 'style-shadow' 'Off' ''
    Assert-StyleStatus 'style-border' 'On' ''
    Send-Key $hw 27
    [void](Wait-Style 'anno-save')
    Assert-StyleStatus 'style-toggle' 'On' 'Collapsed'
    Invoke-Style 'style-toggle'
    [void](Wait-Style 'anno-save')
    Assert-StyleStatus 'style-toggle' 'Off' 'Collapsed'
    Send-Key $hw 27
    Wait-RegionClosed $pair
    Assert-OcrProfile
    if ([IO.Path]::Exists((Join-Path $directory 'capture-copy.png'))){throw 'unexpected side effect'}
}

function Test-Radius {
    $scenario='rounded'
    Open-Style
    Invoke-Style 'style-lock'
    $changed=(Wait-Style 'style-lock').name
    if ($changed -notin '解除比例锁定','Unlock aspect ratio'){throw 'lock not engaged'}
    Invoke-Style 'style-lock'
    Invoke-Style 'style-radius'
    $r=(Wait-Style 'style-level').bounds
    foreach($step in 1..6){Send-Key $hw 39}
    Send-Key $hw 37
    Save-Style 'keyboard'
    [Lexift.Appearance.Desktop]::DragWithCheck($app.Id,$hw,[int]($r.Left+20),[int]($r.Top+$r.Height/2),[int]($r.Width*0.6),0,[Action]{
        [StyleCancel]::CancelDrag($app.Id,$hw)
        [Threading.Thread]::Sleep(140)
    })
    [void](Wait-Style 'style-level' -Gone)
    Save-Style 'rollback'
    Copy-Style 'rounded'
    $scenario='limit'
    Open-Style
    Invoke-Style 'style-radius'
    $r=(Wait-Style 'style-level').bounds
    [Lexift.Appearance.Desktop]::Drag($app.Id,$hw,[int]($r.Left+14),[int]($r.Top+$r.Height/2),[int]($r.Width+25),0)
    Save-Style 'drag'
    Send-Key $hw 27
    [void](Wait-Style 'anno-save')
    Copy-Style 'limit'
}

function Test-Shadow {
    $scenario='shadow'
    Open-Style
    Invoke-Style 'style-toggle'
    [void](Wait-Style 'style-auto')
    Save-Style 'panel'
    Invoke-Style 'style-shadow-color'
    Invoke-Style 'style-spectrum'
    Invoke-Style 'style-brightness'
    Set-StyleHex '1234'
    [void](Wait-Style 'style-apply' -Disabled)
    Save-Style 'invalid'
    Send-Key $hw 27
    [void](Wait-Style 'style-auto')
    $c=$desktopSource.Current
    [Lexift.Appearance.Desktop]::Move(($c.X+120),($c.Y+120))
    [void](Wait-Style 'style-auto' -Gone)
    [void](Wait-Style 'anno-save')
    Invoke-Style 'style-toggle' -Hover
    [void](Wait-Style 'style-auto')
    Copy-Style 'shadow'
}

function Test-StyleSeam {
    $scenario='seam'
    $script:stage="$scale-seam"
    $script:pair=Open-Screen $scale
    $left,$right=@($desktopSource.Displays|Sort-Object X)
    if ($left.X+$left.Width -ne $right.X){throw 'displays are not adjacent'}
    $x=[int]$right.X
    $y=[Math]::Max([int]$left.Y,[int]$right.Y)+320
    if ($desktopSource.Current.X -eq $left.X) {
        [Lexift.Appearance.Desktop]::Drag($app.Id,$pair.main,($x-180),$y,379,109)
    }else{
        [Lexift.Appearance.Desktop]::Drag($app.Id,$pair.main,($x+199),($y+109),-379,-109)
    }
    $script:hw=$pair.second
    [void](Wait-Controls $hw @('anno-copy','capture-size'))
    Invoke-Style 'style-toggle'
    Invoke-Style 'style-border'
    if ((Wait-Style 'capture-size').name -cne '380 × 110'){throw 'selection shifted across DPI'}
    [Threading.Thread]::Sleep(175)
    foreach($window in $pair.main,$pair.second){
        $frame=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
        # The dimensions badge floats over the top edge at the screen
        # boundary. Compare unobscured strips on the bottom edge instead.
        $px=if ($frame.Left -eq $left.X){$x-90}else{$x+10}
        $sample=Save-Client $window "$scale-seam-$([Lexift.Appearance.Desktop]::GetDpiForWindow($window))"
        if ($sample.CountRegion('FFFFFF',2,($px-$frame.Left),($y+118-$frame.Top),80,32) -ne 2560){
            throw 'physical edge changed between viewports'
        }
    }
    $script:stage="$scale-seam-output"
    Send-Key $hw 67 17
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 480 210
    try {
        $a=[Drawing.ColorTranslator]::FromHtml($left.Color).ToArgb()
        $b=[Drawing.ColorTranslator]::FromHtml($right.Color).ToArgb()
        $white=[Drawing.Color]::White.ToArgb()
        for($row=0;$row -lt 210;++$row){
            for($col=0;$col -lt 480;++$col){
                $expected=if($row -lt 50 -or $row -ge 160 -or $col -lt 50 -or $col -ge 430){$white}
                    elseif ($col -lt 230){$a}else{$b}
                if ($image.GetPixel($col,$row).ToArgb() -ne $expected){throw 'seam output differs'}
            }
        }
        Write-Record 'pixels.jsonl' @{test=$stage;channels=4;count=100800;border=50;split=230;preview_both=$true}
    } finally {$image.Dispose()}
}

function Test-Border {
    $scenario='border'
    Open-Style
    Invoke-Style 'style-toggle'
    Invoke-Style 'style-border'
    Send-Key $hw 37
    Invoke-Style 'style-border-color'
    Set-StyleHex '30A3D5'
    Save-Style 'palette'
    Send-Key $hw 13
    [void](Wait-Style 'style-auto')
    Save-Style 'color' -Border
    Invoke-Style 'style-auto'
    Wait-RememberedStyle $true
    Invoke-Style 'style-radius'
    foreach($step in 1..5){Send-Key $hw 39}
    Save-Style 'both' -Border
    Send-Key $hw 83 17
    $dialog=Wait-Window $saveTitle
    $tree=Wait-Controls $dialog @('picture-save-dimensions','picture-save-submit')
    if ($tree['picture-save-dimensions'].name -cne '458 × 282 px'){throw 'padding not reflected in output'}
    Save-Client $dialog "$scale-frozen"|Out-Null
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    Wait-RegionClosed $pair
    Assert-StyleOutput 'both' 'output.png'
    $scenario='restart'
    Stop-Style
    Start-Style
    Open-Style
    Save-Style 'saved' -Border
    Send-Key $hw 84 17
    Wait-RegionClosed $pair
    $pin=[Lexift.Appearance.Desktop]::Find($app.Id,$pinTitle)
    $client=[Lexift.Appearance.Desktop]::Client($app.Id,$pin)
    if ($client.Width -ne 458 -or $client.Height -ne 282){throw 'pin size mismatch'}
    Save-Client $pin "$scale-pin"|Out-Null
    Assert-StyleOutput 'border'
    [Lexift.Appearance.Desktop]::Close($app.Id,$pin)
    Wait-Window $pinTitle -Closed
    $scenario='disabled'
    Open-Style
    Invoke-Style 'style-toggle'
    Wait-RememberedStyle $false
    Send-Key $hw 27
    Wait-RegionClosed $pair
    Stop-Style
    Start-Style
    Open-Style
    Copy-Style 'plain'
}

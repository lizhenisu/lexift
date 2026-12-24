#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Assert-PinEditStep([int]$Index) {
    Confirm-PictureFixture
    $size=if ($Index -in 0,5,6,7) {'400 × 240 px'} else {"$cut × 240 px"}
    $wantUndo=$Index -notin 6,9
    $wantRedo=$Index -in 5,6,7
    $time=[Diagnostics.Stopwatch]::StartNew()
    do {
        if (![Desktop]::Owned($app.Id,$pin) -or [Pin]::Passive($app.Id,$pin)) {throw 'pin edit ended early'}
        $tree=Wait-PictureReady $pin $size
        if ($tree['picture-undo'].enabled -eq $wantUndo -and $tree['picture-redo'].enabled -eq $wantRedo -and
            [Desktop]::GetForegroundWindow() -eq $pin) {return}
        if ($time.ElapsedMilliseconds -gt 2300){throw 'pin edit state changed'}
        [Threading.Thread]::Sleep(24)
    } while ($true)
}

function Save-PinEditStep([ValidateRange(0,9)][int]$Index) {
    $script:stage="$tag/pin-frame-$Index"
    Assert-PinEditStep $Index
    if ($identity -cnotmatch '^p(en|zh)(96|120)-[a-f0-9]{32}$' -or
        $directory -cne (Join-Path $root "target/m3/profiles/$identity")){throw 'sequence fixture changed'}
    $save=$Index -eq 3
    $name=if ($save){'output.png'}else{'copied.png'}
    $path=Join-Path $directory $name
    $kept=Join-Path $directory "sequence-$Index.png"
    if ([Native]::Inspect($path,$false) -or [Native]::Inspect($kept,$false)){throw 'sequence fixture changed'}
    if ($save) {
        Send-Key $pin 83 17
        $dialog=Wait-Window $saveTitle
        [void](Wait-Controls $dialog @('picture-save-submit'))
        Save-PictureFrame $dialog 'hidden-save'
        Invoke-Control $dialog 'picture-save-submit'
        Wait-Window $saveTitle -Closed
        [void](Wait-Window $pinTitle)
    } else {
        Send-Key $pin 67 17
    }
    $time=[Diagnostics.Stopwatch]::StartNew()
    do {
        $token=[Native]::Inspect($path,$false)
        if ($token){break}
        if ($time.ElapsedMilliseconds -gt 3200){throw 'sequence output missing'}
        [Threading.Thread]::Sleep(22)
    } while ($true)
    Assert-PinEditStep $Index
    if ([Native]::Inspect($path,$false) -cne $token -or [IO.FileInfo]::new($path).Length -gt 2000000) {
        throw 'sequence fixture changed'
    }
    Move-Item -LiteralPath $path -Destination $kept
    if ([Native]::Inspect($kept,$false) -cne $token){throw 'sequence fixture changed'}
    if ($Index -eq 0){Read-FirstStroke $kept}
    Write-Record 'checks.jsonl' @{test=$stage;frame=$Index;save=$save;hidden=$Index -in 2,3;
        undo=$Index -notin 6,9;redo=$Index -in 5,6,7;editing=$true}
}

function Switch-PinInk([ValidateSet('hide','show')][string]$Action) {
    $script:stage="$tag/$Action"
    Send-Key $pin 121 16
    $menu=Wait-Window $popupTitle
    $name="picture-menu-$Action-marks"
    [void](Wait-Controls $menu @('picture-menu-done',$name))
    Invoke-Control $menu $name
    Wait-Window $popupTitle -Closed
    [void](Wait-Window $pinTitle)
    Save-PictureFrame $pin "$Action-marks"
}

function Measure-PinEditOverlay([string]$Name, [int]$X, [int]$Y) {
    $file=Join-Path $evidence "$tag-$Name.png"
    if (!$key -or ![Native]::Inspect($file,$false) -or [IO.FileInfo]::new($file).Length -gt 5000000) {
        throw 'sequence fixture changed'
    }
    $frame=[Drawing.Bitmap]::new($file)
    try {
        $red=0
        $bottom=0
        # The top midpoint of the 200 x 130 rectangle is a white or dark
        # manipulation handle until cropping takes over the canvas.
        foreach ($dx in -1..1) {
            foreach ($dy in -1..1) {
                if (Test-RedSample ($frame.GetPixel($X+$dx,$Y-65+$dy))) {++$red}
                # Solid green in the last four rows of the input image.
                $px=$frame.GetPixel($X+60+$dx,$Y+117+$dy)
                if ([Math]::Abs($px.R-31) -le 24 -and [Math]::Abs($px.G-166) -le 24 -and
                    [Math]::Abs($px.B-136) -le 24) {++$bottom}
            }
        }
        Write-Record 'checks.jsonl' @{test=$stage;sample=$Name;top_red=$red;bottom_green=$bottom}
        if (($Name -eq 'rectangle' -and ($red -ne 0 -or $bottom -ne 9)) -or
            ($Name -eq 'cut' -and $red -ne 9)){throw 'pin handles or toolbar overlap'}
    } finally {$frame.Dispose()}
}

function Test-PinEditSequence {
    $script:stage="$tag/start-edit"
    $pin=Wait-ImagePin 400 240
    Wait-TestFocus
    Open-PinEditor
    [void](Wait-PictureReady $pin '400 × 240 px')
    $tools=@('anno-rectangle','anno-pointer','picture-stage')
    $tree=Wait-Controls $pin $tools
    if ($tree['anno-rectangle'].selected -ne $true){Invoke-Control $pin 'anno-rectangle'}
    $script:stage="$tag/rectangle-width"
    Set-InkWidth $pin 12
    $script:stage="$tag/space"
    foreach ($choice in 'anno-pointer','anno-rectangle') {
        Send-Key $pin 32
        $tree=Wait-Controls $pin $tools @($choice)
        $other=if ($choice -eq 'anno-pointer'){'anno-rectangle'}else{'anno-pointer'}
        if ($tree[$choice].selected -ne $true -or $tree[$other].selected -eq $true){throw 'pin tool toggle failed'}
    }
    $box=[Desktop]::Client($app.Id,$pin)
    $area=$tree['picture-stage']
    $x=[int]($box.Left+$area.x+$area.width/2)
    $y=[int]($box.Top+$area.y+$area.height/2)
    [Desktop]::Drag($app.Id,$pin,($x-100),($y-65),200,130)
    Save-PictureFrame $pin 'rectangle'
    Measure-PinEditOverlay rectangle ($x-$box.Left) ($y-$box.Top)
    Save-PinEditStep 0
    $script:stage="$tag/crop"
    Invoke-Control $pin 'picture-crop'
    $area=(Wait-Controls $pin @('picture-stage','picture-crop-apply'))['picture-stage']
    $x=[int]($box.Left+$area.x+$area.width/2)-200
    $y=[int]($box.Top+$area.y+$area.height/2)
    [Desktop]::Drag($app.Id,$pin,$x,$y,120,0)
    Save-PictureFrame $pin 'cut'
    Measure-PinEditOverlay cut ($x+200-$box.Left) ($y-$box.Top)
    Invoke-Control $pin 'picture-crop-apply'
    Wait-Absent $pin @('picture-crop-apply')
    [Threading.Thread]::Sleep(175)
    $size=(Wait-Controls $pin @('picture-dimensions'))['picture-dimensions'].name
    if ($size -cnotmatch '^([0-9]+) × 240 px$'){throw 'sequence crop changed height'}
    $cut=[int]$Matches[1]
    if ($cut -notin 278..282){throw 'sequence crop missed the edge'}
    Save-PinEditStep 1
    Switch-PinInk hide
    Save-PinEditStep 2
    Save-PinEditStep 3
    Switch-PinInk show
    Save-PinEditStep 4
    foreach ($index in 5..8) {
        $command=if ($index -le 6){90}else{89}
        Send-Key $pin $command 17
        Save-PinEditStep $index
    }
    $script:stage="$tag/restore"
    Invoke-Control $pin 'picture-done'
    if ((Wait-ImagePin $cut 240) -ne $pin){throw 'pin edit state changed'}
    Wait-TestFocus
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    $old=$pin
    Invoke-PictureAction 'pin.restore' 'reopen pin'
    $pin=Wait-ImagePin $cut 240
    if ($old -eq $pin -or [Desktop]::Alive($app.Id,$old)){throw 'retained closed pin'}
    Wait-TestFocus
    Open-PinEditor
    Save-PinEditStep 9
    $script:stage="$tag/verify-pin"
    $result=python -I -B $oracle --pin $identity $cut | ConvertFrom-Json
    if ($LASTEXITCODE -or $result.frames -ne 10){throw 'sequence pixels changed'}
    Write-Record 'checks.jsonl' @{test=$stage;cut=$cut;frames=$result.frames;compared=$result.pixels;
        ink=$result.changed;rgba=$result.rgba;clipboard=$false}
    Invoke-Control $pin 'picture-done'
    [void](Wait-ImagePin $cut 240)
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
}

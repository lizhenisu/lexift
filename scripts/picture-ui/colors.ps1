using namespace Lexift.Appearance
using namespace Lexift.PictureTests

function Assert-PinTone {
    param([string]$Name,[int]$Brightness=0,[int]$Contrast=0,[switch]$Gray,[switch]$Invert,
        [switch]$Horizontal,[switch]$Vertical)
    Confirm-PictureFixture
    [void](Save-Client $pin "$tag-$Name")
    $image=[Drawing.Bitmap]::new((Join-Path $evidence "$tag-$Name.png"))
    try {
        if ($image.Width -ne 400 -or $image.Height -ne 240){throw 'unexpected adjustment extent'}
        $back=$image.GetPixel(200,120)
        $worst=0.
        foreach($patch in @(@(80,100,59,107,216,255),@(310,98,31,166,136,255),
                           @(320,20,244,178,69,255),@(10,102,255,0,255,128))){
            $x=if($Horizontal){399-$patch[0]}else{$patch[0]}
            $y=if($Vertical){239-$patch[1]}else{$patch[1]}
            $pixel=$image.GetPixel($x,$y)
            $alpha=$patch[5]
            $visible=@(2..4|ForEach-Object {[Math]::Round($patch[$_]*$alpha/255.,[MidpointRounding]::AwayFromZero)})
            if($Gray){
                $value=[Math]::Round(($visible[0]*54+$visible[1]*183+$visible[2]*19)/256.,[MidpointRounding]::AwayFromZero)
                $visible=@($value,$value,$value)
            }
            $i=0
            foreach($channel in 'R','G','B'){
                $v=$visible[$i]
                if($Invert){$v=$alpha-$v}
                $middle=$alpha/2.
                $v=[Math]::Round(($v-$middle)*(1+$Contrast/100.)+$middle,[MidpointRounding]::AwayFromZero)
                $v=[Math]::Clamp([double]$v,0.,[double]$alpha)
                $v+=[Math]::Round($alpha*$Brightness/100.,[MidpointRounding]::AwayFromZero)
                $expected=[Math]::Clamp([double]$v,0.,[double]$alpha)+$back.$channel*(1-$alpha/255.)
                $worst=[Math]::Max([double]$worst,[double][Math]::Abs($expected-$pixel.$channel))
                ++$i
            }
        }
        Write-Record 'checks.jsonl' @{test=$stage;operation=$Name;brightness=$Brightness;contrast=$Contrast;max_channel_error=$worst}
        if($worst -gt 3.){throw 'rendered tone mismatch'}
    } finally {$image.Dispose()}
}

function Test-PinColors {
    $script:stage="$tag/orientation"
    $pin=Wait-ImagePin 400 240
    Wait-TestFocus
    [void](Wait-Controls $pin @('picture-stage'))
    $initial=[Desktop]::Client($app.Id,$pin)
    Invoke-PinChoice @('direction','right')
    [void](Wait-ImagePin 240 400)
    Save-PictureFrame $pin 'right' -Colors -Turned
    Invoke-PinChoice @('direction','left')
    [void](Wait-ImagePin 400 240)
    if(![Desktop]::Client($app.Id,$pin).Equals($initial)){throw 'orientation changed center'}
    Invoke-PinChoice @('direction','horizontal')
    Assert-PinTone 'horizontal' -Horizontal
    Invoke-PinChoice @('direction','vertical')
    Assert-PinTone 'both' -Horizontal -Vertical
    $script:stage="$tag/adjust-locked"
    Invoke-PinChoice @('window','lock')
    foreach($group in 'brightness','contrast'){
        foreach($index in 0,1,2,3,5,6,7,8,4){
            $value=25*($index-4)
            $script:stage="$tag/$group-$index"
            Invoke-PinChoice @('color',$group,"level-$index")
            $options=@{$group=$value}
            Assert-PinTone "$group-$index" -Horizontal -Vertical @options
        }
    }
    $script:stage="$tag/treatment"
    Invoke-PinChoice @('color','invert')
    Assert-PinTone 'invert' -Horizontal -Vertical -Invert
    Invoke-PinChoice @('color','gray')
    Assert-PinTone 'gray-invert' -Horizontal -Vertical -Gray -Invert
    Invoke-PinChoice @('color','reset')
    Assert-PinTone 'reset' -Horizontal -Vertical
    Invoke-PinChoice @('color','gray')
    Invoke-PinChoice @('color','brightness','level-5')
    Invoke-PinChoice @('color','invert')
    Invoke-PinChoice @('color','contrast','level-2')
    Assert-PinTone 'combined' 25 -50 -Horizontal -Vertical -Gray -Invert
    Invoke-PinChoice @('color','brightness','level-4')
    Assert-PinTone 'combined-zero-brightness' 0 -50 -Horizontal -Vertical -Gray -Invert
    Invoke-PinChoice @('color','brightness','level-5')
    $script:stage="$tag/output"
    Invoke-PinChoice @('copy')
    Assert-FixturePixels 'copied' 'treatment'
    Wait-Window 'Lexift Next' -Closed
    Assert-FixturePixels 'fixture' 'source'
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
}

using namespace Lexift.Appearance
using namespace Lexift.Installation

function Assert-PreviewFields {
    $controls=Wait-Preview 'picture-save-name' -Enabled -Focused
    $labels=@{
        'picture-save-name'=$(if($zh){'文件名'}else{'File name'})
        'picture-save-width'=$(if($zh){'宽度'}else{'Width'})
        'picture-save-height'=$(if($zh){'高度'}else{'Height'})
        'picture-save-png'='PNG'
        'picture-save-jpeg'='JPEG'
    }
    foreach ($id in $labels.Keys){
        if (!$controls.ContainsKey($id) -or !$controls[$id].enabled -or $controls[$id].name -cne $labels[$id]){
            throw 'missing accessible field name'
        }
    }
}

function Assert-AlphaSurface {
    param([ValidateSet('jpeg','png','history')][string]$Format,[IntPtr]$Window=$dialog)
    $id=if ($Format -eq 'history'){'images-preview'}else{'picture-save-art'}
    $node=(Wait-Preview $id $Window)[$id]
    $client=[Lexift.Appearance.Desktop]::Client($app.Id,$Window)
    $scale=[Lexift.Appearance.Desktop]::GetDpiForWindow($Window)/96
    # The synthetic source has an 80 × 80 fully transparent square. Read
    # its center, allowing for the single-line detail below the preview.
    $r=[int][Math]::Round(18*$scale)
    $x=[int]($node.bounds.Left-$client.Left+$node.bounds.Width/2)-$r
    $offset=if ($Format -eq 'history'){0}else{16*$scale}
    $y=[int]($node.bounds.Top-$client.Top+$node.bounds.Height/2-$offset)-$r
    if ($x -lt 0 -or $y -lt 0 -or $x+2*$r -gt $client.Width -or $y+2*$r -gt $client.Height){
        throw 'alpha preview sample outside the client'
    }
    $sample=Save-Client $Window "$tag-alpha-$Format"
    $base=if($theme -eq 'dark'){'1C1C25'}else{'FCFCFE'}
    $tile=if($theme -eq 'dark'){'3A3A49'}else{'E3E2EB'}
    $a=$sample.CountRegion($base,2,$x,$y,(2*$r),(2*$r))
    $b=$sample.CountRegion($tile,2,$x,$y,(2*$r),(2*$r))
    $white=$sample.CountRegion('FFFFFF',1,$x,$y,(2*$r),(2*$r))
    $total=4*$r*$r
    Write-Record 'checks.jsonl' @{test=$stage;preview=$Format;total=$total;primary=$a;tile=$b;white=$white}
    if ($Format -eq 'jpeg'){
        if ($white -ne $total){throw 'JPEG preview did not flatten transparency to white'}
    }elseif($a -lt $total*0.35 -or $b -lt $total*0.35 -or $a+$b -lt $total*0.86){
        throw 'preview did not distinguish transparency'
    }
    if ($Format -eq 'history'){
        # The 400 × 240 source is width-limited in this preview. Inspect
        # the letterbox inside the 16 dip padding and outside the bitmap.
        $reserved=($node.bounds.Height-($node.bounds.Width-32*$scale)*0.6)/2
        if ($reserved -lt 36*$scale){throw 'fixture has no measurable letterbox'}
        $margin=[int]($node.bounds.Top-$client.Top+20*$scale)
        $muted=if ($theme -eq 'dark'){'30303D'}else{'F0EFF5'}
        $outside=$sample.CountRegion($muted,2,$x,$margin,(2*$r),8)
        if ($outside -ne 16*$r){throw 'checkerboard outside contained image'}
        Write-Record 'checks.jsonl' @{test=$stage;letterbox=$outside}
    }
}

function Test-ExplicitFormats {
    $scenario='formats'
    $peer=$displays|Where-Object Dpi -ne $dpiValue|Select-Object -First 1
    if ($null -eq $peer){throw 'requires displays with different scales'}
    Set-OutputMarker 'save-picker' 'first'
    $folderPath=Join-Path $directory 'exports'
    $jpeg=Join-Path $folderPath '样本 2.0.jpg'
    $png=Join-Path $folderPath '样本 2.0.png'
    foreach ($encode in 'jpeg','png'){
        Open-Preview
        $script:stage="$tag/$scenario/open-$encode"
        Assert-PreviewFields
        # Type immediately. If the initial name lost focus or the selection
        # was collapsed, the independently verified leaf name will differ.
        $name=if ($encode -eq 'jpeg'){'样本 2.0.PNG'}else{'样本 2.0.JPEG'}
        [Lexift.Appearance.Desktop]::Unicode($app.Id,$dialog,$name)
        [Threading.Thread]::Sleep(135)
        if ($encode -eq 'png'){
            # A typed JPEG extension does not switch formats implicitly.
            [void](Wait-Preview 'picture-save-submit' -Disabled)
            Invoke-Preview 'picture-save-jpeg'
        }
        Invoke-Preview "picture-save-$encode"
        [void](Wait-Preview 'picture-save-submit' -Enabled)
        Invoke-Preview 'picture-save-folder'
        Assert-PreviewFields
        [Lexift.Appearance.Desktop]::Place($app.Id,$dialog,$peer,848,548)
        if ([Lexift.Appearance.Desktop]::GetDpiForWindow($dialog) -ne $peer.Dpi){throw 'display change lost'}
        $tree=Wait-Preview 'picture-save-dimensions' -Name '400 × 240 px'
        $script:stage="$tag/$scenario/peer-$encode"
        Save-PictureFrame $dialog "switched-$encode"
        Assert-AlphaSurface $encode
        Write-Record 'checks.jsonl' @{
            test=$stage;alternate_dpi=$peer.Dpi;png=$tree['picture-save-png'].toggle;jpeg=$tree['picture-save-jpeg'].toggle
        }
        Set-OutputMarker 'save-picker' 'cancel'
        Invoke-Preview 'picture-save-folder'
        Assert-PreviewFields
        if ([IO.Path]::Exists($png) -or ($encode -eq 'jpeg' -and [IO.Path]::Exists($jpeg))){
            throw 'format switch published without explicit confirmation'
        }
        Send-Key $dialog 13
        Wait-Editor
        if ($encode -eq 'jpeg'){
            Assert-OutputJpeg '样本 2.0.jpg'
            $previousJpeg=[Lexift.Installation.Native]::Hash($jpeg)
        }else{
            Assert-OutputPng 'switched'
            if ([Lexift.Installation.Native]::Hash($jpeg) -cne $previousJpeg){throw 'PNG overwrote JPEG'}
        }
        Set-OutputMarker 'save-picker' 'first'
    }
    if ([IO.Directory]::GetFileSystemEntries($folderPath).Length -ne 2){throw 'stray output in selected folder'}
    Assert-FixturePixels 'fixture' 'source'
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";focus=$true;names=$true;cross_dpi=$true;explicit_formats=2}
}

function Assert-FormatSelection([bool]$Jpeg,[bool]$Percent,[switch]$Busy){
    $controls=Wait-Preview 'picture-save-submit' -Disabled:$Busy -Enabled:(!$Busy)
    $choices=@{
        'picture-save-png'=!$Jpeg
        'picture-save-jpeg'=$Jpeg
        'picture-save-pixels'=!$Percent
        'picture-save-percent'=$Percent
        'picture-save-ratio'=$true
    }
    foreach ($id in $choices.Keys){
        $expected=if($choices[$id]){'On'}else{'Off'}
        $item=$controls[$id]
        if ($item.toggle -cne $expected -or $item.enabled -eq $Busy.IsPresent){
            Write-Record 'semantics.json' @{test=$stage;control=$id;state=$item.toggle;wanted=$expected;enabled=$item.enabled}
            throw 'missing or stale UI Automation state'
        }
    }
    Write-Record 'checks.jsonl' @{test=$stage;jpeg=$Jpeg;percent=$Percent;disabled=$Busy.IsPresent;controls=5}
}

function Test-ExportSemantics {
    $scenario='accessibility'
    Open-Preview
    Assert-PreviewFields
    Assert-FormatSelection $false $false
    Invoke-Preview 'picture-save-jpeg'
    Assert-FormatSelection $true $false
    Invoke-Preview 'picture-save-percent'
    Assert-FormatSelection $true $true
    Set-OutputMarker 'save-fault' 'publish'
    Invoke-Preview 'picture-save-submit'
    [void](Wait-Preview 'picture-save-status' -Name $(if($zh){'无法保存图片'}else{"Couldn’t save the image"}))
    Assert-PreviewFields
    $script:stage="$tag/$scenario/recovered"
    Assert-FormatSelection $true $true
    Set-OutputMarker 'save-fault' 'hold'
    Invoke-Preview 'picture-save-submit'
    $script:stage="$tag/$scenario/disabled"
    Assert-FormatSelection $true $true -Busy
    Invoke-Preview 'picture-save-cancel'
    Wait-Editor
    if ([IO.Path]::Exists((Join-Path $directory 'output.jpg')) -or
        [IO.Directory]::GetFiles($directory,'.lexift-next-*.part').Length){throw 'cancelled output leaked'}
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";disabled_preserved=$true;states=25}
}

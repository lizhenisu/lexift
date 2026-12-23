using namespace Lexift.Appearance

# Measure the bitmap already captured by Save-Client. All pixel coordinates
# are relative to that verified HWND. The two fixture images have opaque
# content on all four edges and a contrasting background around the preview.
function Measure-HistoryPreview {
    param([Pixels]$Frame,[int]$X,[int]$Y,[int]$Width,[int]$Height,
          [int]$ImageWidth,[int]$ImageHeight,[int]$Dpi,[ValidateSet('light','dark')][string]$Mode)
    if ($Dpi -notin 96,120 -or $X -lt 0 -or $Y -lt 0 -or $Width -lt 100 -or $Height -lt 100 -or
        $X+$Width -gt $Frame.Width -or $Y+$Height -gt $Frame.Height -or
        $ImageWidth -lt 1 -or $ImageHeight -lt 1){throw 'preview outside verified client'}
    $background=if($Mode -ceq 'light'){'F0EFF5'}else{'30303D'}
    $pad=16*$Dpi/96
    $scale=[Math]::Min(($Width-2*$pad)/$ImageWidth,($Height-2*$pad)/$ImageHeight)
    $w=[int]($ImageWidth*$scale)
    $h=[int]($ImageHeight*$scale)
    if ($w -lt 28 -or $h -lt 28){throw 'fixture too small to check all four edges'}
    $left=$X+[int](($Width-$w)/2)
    $top=$Y+[int](($Height-$h)/2)
    $right=$left+$w
    $bottom=$top+$h
    # Exclude the two boundary pixels where GPUI and UIA round differently.
    $outside=@(
        @(($X+2),($Y+2),($Width-4),($top-$Y-4)),
        @(($X+2),($bottom+2),($Width-4),($Height+$Y-$bottom-4)),
        @(($X+2),($Y+2),($left-$X-4),($Height-4)),
        @(($right+2),($Y+2),($Width+$X-$right-4),($Height-4))
    )
    $inside=@(
        @(($left+4),($top+4),($w-8),3),
        @(($left+4),($bottom-7),($w-8),3),
        @(($left+4),($top+4),3,($h-8)),
        @(($right-7),($top+4),3,($h-8))
    )
    $border=0
    foreach($box in $outside){
        $count=$Frame.CountRegion($background,2,$box[0],$box[1],$box[2],$box[3])
        if ($count -ne $box[2]*$box[3]){throw 'image outside fitted preview'}
        $border+=$count
    }
    foreach($box in $inside){
        $count=$Frame.CountRegion($background,2,$box[0],$box[1],$box[2],$box[3])
        if ($count -gt $box[2]*$box[3]*0.25){throw 'missing fitted image edge'}
    }
    return @{x=$left;y=$top;width=$w;height=$h;edges=$inside.Count;border_samples=$border}
}

function Test-HistoryFit {
    $box=[Drawing.Rectangle]::new(0,0,260,224)
    foreach($sample in 'full','overflow','partial') {
        $image=[Drawing.Bitmap]::new($box.Width,$box.Height)
        try {
            $graphics=[Drawing.Graphics]::FromImage($image)
            try {
                $graphics.Clear([Drawing.Color]::FromArgb(240,239,245))
                $solid=[Drawing.Brushes]::Navy
                switch ($sample) {
                    full     {$graphics.FillRectangle($solid,97,16,66,192)}
                    overflow {$graphics.FillRectangle($solid,16,16,228,666)}
                    partial  {$graphics.FillRectangle($solid,97,16,66,128)}
                }
            } finally {$graphics.Dispose()}
            $data=$image.LockBits($box,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
            try {$frame=[Pixels]::new($data.Scan0,$data.Stride,$box.Width,$box.Height)}
            finally {$image.UnlockBits($data)}
        }finally{$image.Dispose()}
        try {$fit=Measure-HistoryPreview $frame 0 0 260 224 250 730 96 'light'}
        catch {
            if (($sample -ceq 'overflow' -and $_.Exception.Message -ceq 'image outside fitted preview') -or
                ($sample -ceq 'partial' -and $_.Exception.Message -ceq 'missing fitted image edge')){continue}
            throw
        }
        if ($sample -cne 'full' -or $fit.width -ne 66 -or $fit.height -ne 192){throw 'preview control failed'}
    }
}

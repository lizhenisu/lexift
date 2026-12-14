# Generate the NSIS bitmaps locally from the application's own icon.
# The small right header and the wider welcome artwork use the same accent.
using namespace System.Drawing
using namespace System.Drawing.Drawing2D
function New-InstallerArt {
    param([Parameter(Mandatory)][string]$IconPath,[Parameter(Mandatory)][string]$Destination)
    Add-Type -AssemblyName System.Drawing.Common
    $icon=[Icon]::new($IconPath,128,128)
    $mark=$icon.ToBitmap()
    try {
        foreach($kind in 'welcome','header') {
            $sidebar=$kind -eq 'welcome'
            $width=if($sidebar){328}else{300}
            $height=if($sidebar){628}else{114}
            $bitmap=[Bitmap]::new($width,$height,[Imaging.PixelFormat]::Format24bppRgb)
            $canvas=[Graphics]::FromImage($bitmap)
            try {
                $canvas.SmoothingMode=[SmoothingMode]::AntiAlias
                $canvas.InterpolationMode=[InterpolationMode]::HighQualityBicubic
                $canvas.Clear([Color]::White)
                if ($sidebar) {
                    $wash=[LinearGradientBrush]::new([Rectangle]::new(0,0,$width,$height),
                        [Color]::FromArgb(245,242,254),[Color]::FromArgb(221,213,248),65.0)
                    try { $canvas.FillRectangle($wash,0,0,$width,$height) } finally { $wash.Dispose() }
                    foreach($i in 0..2) {
                        $y=535 - 55*$i
                        $shape=[GraphicsPath]::new()
                        $fill=[SolidBrush]::new([Color]::FromArgb((48+22*$i),149,120,222))
                        $edge=[Pen]::new([Color]::FromArgb(170,255,255,255),2)
                        try {
                            $shape.AddBezier(-8,($y+84),65,($y+61),156,($y+4),351,($y-12))
                            $shape.AddLine(351,663,-8,663)
                            $shape.CloseFigure()
                            $canvas.FillPath($fill,$shape)
                            $canvas.DrawPath($edge,$shape)
                        } finally { $edge.Dispose(); $fill.Dispose(); $shape.Dispose() }
                    }
                    $canvas.DrawImage($mark,100,147,128,128)
                } else {
                    $canvas.DrawImage($mark,194,20,74,74)
                }
                $bitmap.Save((Join-Path $Destination "$kind.bmp"),[Imaging.ImageFormat]::Bmp)
            } finally {
                $canvas.Dispose()
                $bitmap.Dispose()
            }
        }
    } finally {
        $mark.Dispose()
        $icon.Dispose()
    }
}

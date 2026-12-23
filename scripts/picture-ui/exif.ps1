using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Get-ExifBytes([ValidateRange(1,8)][int]$Orientation) {
    $bitmap=[Drawing.Bitmap]::new(320,192)
    $memory=[IO.MemoryStream]::new()
    try {
        $surface=[Drawing.Graphics]::FromImage($bitmap)
        try {
            $colors='3b6bd8','1fa688','f4b245','d64967'
            foreach($index in 0..3){
                $brush=[Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml("#"+$colors[$index]))
                try {$surface.FillRectangle($brush,[int](($index%2)*160),[int](($index -shr 1)*96),160,96)}
                finally {$brush.Dispose()}
            }
        } finally {$surface.Dispose()}
        $bitmap.Save($memory,[Drawing.Imaging.ImageFormat]::Jpeg)
        $jpeg=$memory.ToArray()
    }finally{$memory.Dispose();$bitmap.Dispose()}
    $segment=[Convert]::FromHexString('FFE1002245786966000049492A0008000000010012010300010000000000000000000000')
    if($segment.Length -ne 36 -or $jpeg[0] -ne 255 -or $jpeg[1] -ne 216){throw 'invalid base JPEG'}
    $segment[28]=$Orientation
    $packed=[byte[]]::new($jpeg.Length+$segment.Length)
    [Array]::Copy($jpeg,0,$packed,0,2)
    [Array]::Copy($segment,0,$packed,2,$segment.Length)
    [Array]::Copy($jpeg,2,$packed,38,($jpeg.Length-2))
    return ,$packed
}

function Confirm-ExifSample {
    foreach($index in 1..8){
        $bytes=Get-ExifBytes $index
        $stream=[IO.MemoryStream]::new($bytes)
        try {
            $jpeg=[Drawing.Bitmap]::new($stream)
            try {
                if($jpeg.Width -ne 320 -or $jpeg.Height -ne 192 -or $jpeg.GetPropertyItem(274).Value[0] -ne $index){
                    throw 'native EXIF tag verification'
                }
            }finally{$jpeg.Dispose()}
        }finally{$stream.Dispose()}
    }
}

function New-ExifFixture {
    # Use the same fixed test path as the PNG sample. Its deliberately
    # misleading suffix ensures the editor detects the content format.
    $bytes=Get-ExifBytes $rotation
    $path=Join-Path $directory 'fixture.png'
    $stream=[IO.File]::Open($path,[IO.FileMode]::CreateNew)
    try {$stream.Write($bytes,0,$bytes.Length)}finally{$stream.Dispose()}
    $script:jpegDigest=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
    if([Native]::Hash($path) -cne $jpegDigest){throw 'JPEG source changed'}
}

function Test-ExifImage {
    $script:stage="$tag/open"
    $editor=Wait-Window $editorTitle
    $w=if($rotation -lt 5){320}else{192}
    $h=if($rotation -lt 5){192}else{320}
    [void](Wait-PictureReady $editor "$w × $h px")
    if($rotation -in 1,5,7){Save-PictureFrame $editor 'oriented'}
    $script:stage="$tag/copy"
    Send-Key $editor 67 17
    $path=Join-Path $directory 'copied.png'
    $initial=Join-Path $directory 'fixture.png'
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while(-not [Native]::Inspect($path,$false)){
        if($clock.ElapsedMilliseconds -gt 4000){throw 'missing image output'}
        [Threading.Thread]::Sleep(24)
    }
    Confirm-PictureFixture
    if([Native]::Hash($initial) -cne $jpegDigest -or [IO.FileInfo]::new($path).Length -gt 2000000){throw 'unexpected EXIF fixture'}
    $raw=[Drawing.Bitmap]::new($initial)
    try {
        $image=[Drawing.Bitmap]::new($path)
        try {
            if($image.Width -ne $w -or $image.Height -ne $h -or $raw.Width -ne 320 -or $raw.Height -ne 192){throw 'oriented size'}
            $read=[Drawing.Imaging.ImageLockMode]::ReadOnly
            $format=[Drawing.Imaging.PixelFormat]::Format32bppArgb
            $a=$raw.LockBits([Drawing.Rectangle]::new(0,0,320,192),$read,$format)
            try {
                $b=$image.LockBits([Drawing.Rectangle]::new(0,0,$w,$h),$read,$format)
                try {$errorBound=[Pin]::ExifDifference($a.Scan0,$a.Stride,$b.Scan0,$b.Stride,$rotation)}
                finally {$image.UnlockBits($b)}
            } finally {$raw.UnlockBits($a)}
        }finally{$image.Dispose()}
    }finally{$raw.Dispose()}
    Write-Record 'checks.jsonl' @{test=$stage;tag=$rotation;width=$w;height=$h;pixels=$w*$h;max_channel_error=$errorBound;decoder='GDI+'}
    if($errorBound -gt 8){throw 'JPEG orientation or channel error'}
    Wait-Window 'Lexift Next' -Closed
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
}

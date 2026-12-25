using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests
using namespace System.Drawing
using namespace System.Drawing.Imaging

function Measure-PictureRaster([Bitmap]$Bitmap) {
    $area=[Rectangle]::new(0,0,$Bitmap.Width,$Bitmap.Height)
    $bits=$Bitmap.LockBits($area,[ImageLockMode]::ReadOnly,[PixelFormat]::Format32bppArgb)
    try {
        return @{
            width=$Bitmap.Width
            height=$Bitmap.Height
            rgba=[Pin]::RgbaHash($bits.Scan0,$bits.Stride,$Bitmap.Width,$Bitmap.Height).ToLowerInvariant()
        }
    } finally {$Bitmap.UnlockBits($bits)}
}

function Read-PictureRaster([string]$Name,[int]$Left=0) {
    if($Name -notin 'fixture.png','copied.png','upright.png'){throw 'unrecognized raster'}
    Confirm-PictureFixture
    $path=Join-Path $directory $Name
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while (![Native]::Inspect($path,$false)) {
        if($watch.ElapsedMilliseconds -gt 4600){throw 'missing image output'}
        [Threading.Thread]::Sleep(20)
    }
    if([IO.FileInfo]::new($path).Length -gt 4000000){throw 'oversized synthetic output'}
    $image=[Bitmap]::new($path)
    try {
        if($image.RawFormat.Guid -ne [ImageFormat]::Png.Guid -or
            $image.Width -gt 900 -or $image.Height -gt 900 -or
            $Left -lt 0 -or $Left -ge $image.Width){throw 'wrong synthetic PNG'}
        if($Left -eq 0){return Measure-PictureRaster $image}
        $area=[Rectangle]::new($Left,0,($image.Width-$Left),$image.Height)
        $part=$image.Clone($area,[PixelFormat]::Format32bppArgb)
        try {return Measure-PictureRaster $part} finally {$part.Dispose()}
    } finally {$image.Dispose()}
}

function Get-GrayRecognitionReference {
    Confirm-PictureFixture
    $path=Join-Path $directory 'upright.png'
    if(![Native]::Inspect($path,$false) -or [IO.FileInfo]::new($path).Length -gt 256000){throw 'unexpected gray reference'}
    $image=[Bitmap]::new($path)
    try {
        if($image.Width -ne 448 -or $image.Height -ne 256){throw 'reference dimensions changed'}
        for($y=0; $y -lt $image.Height; ++$y){
            for($x=0; $x -lt $image.Width; ++$x){
                $pixel=$image.GetPixel($x,$y)
                if($pixel.A -ne 255){throw 'unexpected alpha in opaque reference'}
                if($pixel.R -eq $pixel.G -and $pixel.G -eq $pixel.B){continue}
                $v=(54*$pixel.R+183*$pixel.G+19*$pixel.B+128) -shr 8
                $image.SetPixel($x,$y,[Color]::FromArgb(255,$v,$v,$v))
            }
        }
        return Measure-PictureRaster $image
    } finally {$image.Dispose()}
}

function New-PictureRecognitionFixture {
    Assert-OcrProfile
    $image=[Bitmap]::new(448,256,[PixelFormat]::Format32bppArgb)
    try {
        $g=[Graphics]::FromImage($image)
        $font=[Font]::new('Arial',42,[FontStyle]::Regular,[GraphicsUnit]::Pixel)
        try {
            $g.Clear([Color]::White)
            $g.TextRenderingHint=[System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
            if ($suite -eq 'ocrLines') {
                $g.DrawString('Morning light',$font,[Brushes]::Black,[PointF]::new(84,36))
                $cn=[Font]::new('Microsoft YaHei',42,[FontStyle]::Regular,[GraphicsUnit]::Pixel)
                try {
                    $g.DrawString('本地识别',$cn,[Brushes]::Black,[PointF]::new(126,136))
                } finally {$cn.Dispose()}
            } elseif ($suite -ne 'ocrBlank') {
                $g.DrawString('Morning light',$font,[Brushes]::Black,[PointF]::new(84,97))
            }
        } finally {$font.Dispose(); $g.Dispose()}
        # Small non-text corner marks distinguish orientation and channel order.
        foreach ($x in 4..19) {
            $image.SetPixel($x,3,[Color]::FromArgb(255,183,219,245))
            $image.SetPixel((425+$x),246,[Color]::FromArgb(255,242,217,147))
        }
        $script:baseline=Measure-PictureRaster $image
        if($suite -eq 'ocrPin'){
            $image.Save((Join-Path $directory 'upright.png'),[ImageFormat]::Png)
            $image.RotateFlip([RotateFlipType]::Rotate270FlipX)
        }
        $script:fixtureRaster=Measure-PictureRaster $image
        $image.Save((Join-Path $directory 'fixture.png'),[ImageFormat]::Png)
    } finally {$image.Dispose()}
    if($suite -in 'ocrEditor','ocrPair','ocrFocus','ocrMenuClose','ocrExit'){
        [IO.File]::WriteAllText((Join-Path $directory 'picture-ocr-delay'),'browse')
    }
    if($suite -eq 'ocrFault'){
        [IO.File]::WriteAllText((Join-Path $directory 'capture-text.tmp'),'blocked')
    }
}

function Wait-PictureRecognitionStart([int]$Count) {
    $path=Join-Path $directory 'picture-ocr-ready'
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-PictureFixture
        if([Native]::Inspect($path,$false) -and [IO.FileInfo]::new($path).Length -eq $Count){return}
        [Threading.Thread]::Sleep(15)
    } while($watch.ElapsedMilliseconds -lt 3200)
    throw 'picture recognition did not start'
}

function Get-PictureTextHash([string]$Text) {
    return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($Text)))
}

function Wait-PictureRecognition {
    param([int]$Count,[hashtable]$Raster,[int]$Copies,[string]$Words='Morning light',[switch]$NoCopy)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $proof=Join-Path $directory 'picture-ocr.jsonl'
    $textPath=Join-Path $directory 'capture-text.sha256'
    do {
        Confirm-PictureFixture
        if([Native]::Inspect($proof,$false)){
            if([IO.FileInfo]::new($proof).Length -gt 65536){throw 'unexpected proof size'}
            try {$contents=[IO.File]::ReadAllText($proof)} catch [IO.IOException] {$contents=''}
            if($contents.EndsWith([char]10)){
                $rows=@($contents.TrimEnd() -split '\r?\n'|ForEach-Object {ConvertFrom-Json -InputObject $_})
                if($rows.Count -ge $Count){break}
            }
        }
        if($timer.ElapsedMilliseconds -gt 17000){throw 'picture recognition timeout'}
        [Threading.Thread]::Sleep(24)
    }while($true)
    $last=$rows[-1]
    $accepted=@($rows|Where-Object copied -eq $true).Count
    $pixels=$last.width -eq $Raster.width -and $last.height -eq $Raster.height -and $last.rgba -ceq $Raster.rgba
    $identity=[Native]::Inspect($textPath,$false)
    $matchesText=if($Copies){
        $identity -and [IO.FileInfo]::new($textPath).Length -eq 64 -and
            [IO.File]::ReadAllText($textPath) -ieq (Get-PictureTextHash $Words)
    } else {!$identity}
    Write-Record 'checks.jsonl' @{test=$stage;attempts=$rows.Count;copied=$last.copied;copies=$accepted;
        expected=$Copies;width=$last.width;height=$last.height;rgba_equal=$pixels;text_equal=$matchesText;
        elapsed_ms=$timer.ElapsedMilliseconds;independent='GDI+'}
    if(!$pixels -or !$matchesText -or $accepted -ne $Copies -or $rows.Count -ne $Count -or
        $last.copied -eq [bool]$NoCopy){throw 'recognition proof mismatch'}
}

function Add-PictureRecognitionMark([IntPtr]$Window,[switch]$PinMode) {
    if(!$PinMode){Invoke-Control $Window 'picture-annotate'}
    $tree=Wait-Controls $Window @('anno-pencil','picture-stage')
    if($tree['anno-pencil'].selected -ne $true){Invoke-Control $Window 'anno-pencil'}
    $bounds=[Desktop]::Client($app.Id,$Window)
    $stageNode=$tree['picture-stage']
    $x=[int]($bounds.Left+$stageNode.x+$stageNode.width/2)
    $y=[int]($bounds.Top+$stageNode.y+$stageNode.height/2)
    [Desktop]::Drag($app.Id,$Window,($x-88),($y-9),158,21)
    [Threading.Thread]::Sleep(210)
    $tree=Wait-Controls $Window @('picture-undo','anno-pencil','picture-ocr')
    if(!$tree['picture-undo'].enabled){throw 'recognition stroke missing'}
    Save-PictureFrame $Window 'marked'
}

function Wait-PictureTimeline([IntPtr]$Window,[string]$Dimensions,[bool]$Undo,[bool]$Redo) {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-PictureReady $Window $Dimensions
        if($tree['picture-undo'].enabled -eq $Undo -and $tree['picture-redo'].enabled -eq $Redo){return}
        [Threading.Thread]::Sleep(25)
    } while($watch.ElapsedMilliseconds -lt 2900)
    Write-Record 'checks.jsonl' @{test=$stage;undo_found=$tree['picture-undo'].enabled;redo_found=$tree['picture-redo'].enabled}
    throw 'undo order changed'
}

function Close-PictureRecognitionEditor([IntPtr]$Editor) {
    [Desktop]::Close($app.Id,$Editor)
    $tree=Wait-Controls $Editor @('picture-modal','picture-save-close')
    $discard=if($tree.ContainsKey('picture-discard')){'picture-discard'}else{'dialog-ok'}
    Invoke-Control $Editor $discard
    Wait-Window $editorTitle -Closed
}

function Test-PictureRecognitionFailure {
    $script:stage="$tag/negative"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '448 × 256 px')
    Invoke-Control $editor 'picture-ocr'
    Wait-PictureRecognition 1 $baseline 0 -NoCopy
    $tip=Wait-VisiblePin 'Lexift Next'
    $tree=Wait-Controls $tip @('tip-status')
    $wanted=switch($suite){
        ocrBlank   {if($zh){'图片中未识别到文字。'}else{'No text found in this image.'}}
        ocrFault   {if($zh){'无法写入剪贴板，请重试。'}else{"Couldn’t write to the clipboard. Try again."}}
        ocrMissing {if($zh){'请在设置中安装或修复文字识别资源。'}else{'Install or repair OCR resources in Settings.'}}
    }
    Save-PictureFrame $tip 'failure'
    if($tree['tip-status'].name -cne $wanted){throw 'incorrect recognition feedback'}
    Write-Record 'checks.jsonl' @{test=$stage;passive_feedback=$true;copy=$false;reason=$suite}
    $tree=Wait-PictureReady $editor '448 × 256 px'
    if($tree['picture-undo'].enabled -or $tree['picture-redo'].enabled){throw 'failure changed document'}
    if([Desktop]::GetForegroundWindow() -ne $editor){throw 'failure stole focus'}
    if($suite -eq 'ocrFault' -and [IO.File]::ReadAllText((Join-Path $directory 'capture-text.tmp')) -cne 'blocked'){
        throw 'copy fault changed placeholder'
    }
    Wait-Window 'Lexift Next' -Closed
    if ($suite -eq 'ocrFault') {
        $script:stage="$tag/retry-copy"
        Confirm-PictureFixture
        $held=Join-Path $directory 'capture-text.tmp'
        $retired=Join-Path $directory 'retired-ocr-placeholder'
        $before=[Native]::Inspect($held,$false)
        if (!$before -or [Native]::Inspect($retired,$false) -or [IO.File]::ReadAllText($held) -cne 'blocked') {
            throw 'OCR placeholder changed'
        }
        Move-Item -LiteralPath $held -Destination $retired
        if ([Native]::Inspect($retired,$false) -cne $before) {throw 'OCR placeholder changed'}
        Invoke-Control $editor 'picture-ocr'
        Wait-PictureRecognition 2 $baseline 1
        $tip=Wait-VisiblePin 'Lexift Next'
        $done=Wait-Controls $tip @('tip-status')
        if ($done['tip-status'].name -cne $(if($zh){'已复制纯文本'}else{'Plain text copied'})) {
            throw 'OCR retry did not settle'
        }
        Wait-Window 'Lexift Next' -Closed
        if ([Desktop]::GetForegroundWindow() -ne $editor -or [Native]::Inspect($retired,$false) -cne $before) {
            throw 'OCR retry did not settle'
        }
    }
    Save-PictureFrame $editor 'recovered'
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
}

function Test-PictureRecognitionEditor {
    $script:stage="$tag/cancel"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '448 × 256 px')
    if((Read-PictureRaster 'fixture.png').rgba -cne $baseline.rgba){throw 'text fixture changed'}
    Invoke-Control $editor 'picture-crop'
    $tree=Wait-Controls $editor @('picture-crop-apply','picture-ocr')
    if($tree['picture-ocr'].enabled){throw 'crop draft enabled OCR'}
    Send-Key $editor 27
    Wait-Absent $editor @('picture-crop-apply')
    Invoke-Control $editor 'picture-ocr'
    Wait-PictureRecognitionStart 1
    $busy=Wait-Controls $editor @('picture-feedback','picture-ocr')
    if($busy['picture-ocr'].enabled -or (!$busy.ContainsKey('picture-output-cancel') -and !$busy.ContainsKey('dialog-cancel'))){throw 'missing cancel action'}
    Send-Key $editor 27
    Wait-PictureRecognition 1 $baseline 0 -NoCopy
    [void](Wait-PictureReady $editor '448 × 256 px')
    if([Desktop]::GetForegroundWindow() -ne $editor -or [Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero){
        throw 'cancellation closed editor or triggered feedback'
    }

    $script:stage="$tag/resize"
    Invoke-Control $editor 'picture-resize'
    [void](Wait-Controls $editor @('picture-width','picture-height','picture-size-apply'))
    Send-Key $editor 65 17
    [Desktop]::Unicode($app.Id,$editor,'336')
    [Threading.Thread]::Sleep(120)
    Invoke-Control $editor 'picture-size-apply'
    [void](Wait-PictureReady $editor '336 × 192 px')
    Invoke-Control $editor 'picture-copy'
    $pixels=Read-PictureRaster 'copied.png'
    if($pixels.width -ne 336 -or $pixels.height -ne 192){throw 'resized dimensions mismatch'}
    [void](Wait-PictureReady $editor '336 × 192 px')
    Wait-Window 'Lexift Next' -Closed
    Add-PictureRecognitionMark $editor

    $script:stage="$tag/browse"
    Invoke-Control $editor 'picture-ocr'
    Wait-PictureRecognitionStart 2
    $tree=Wait-Controls $editor @('picture-feedback','picture-undo','picture-save','picture-crop','picture-ocr','picture-stage','picture-zoom-in')
    if(!$tree.ContainsKey('picture-output-cancel') -and !$tree.ContainsKey('dialog-cancel')){throw 'missing cancel action'}
    foreach($item in 'picture-undo','picture-save','picture-crop','picture-ocr'){
        if($tree[$item].enabled){throw 'editing remained enabled'}
    }
    if($tree.ContainsKey('anno-pencil') -or !$tree['picture-zoom-in'].enabled){throw 'browsing surface unavailable'}
    Send-Key $editor 90 17
    $box=[Desktop]::Client($app.Id,$editor)
    $canvas=$tree['picture-stage']
    $x=[int]($box.Left+$canvas.x+$canvas.width/2)
    $y=[int]($box.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Wheel($app.Id,$editor,$x,$y,8)
    [Threading.Thread]::Sleep(125)
    [Desktop]::Drag($app.Id,$editor,$x,$y,45,-35)
    Save-PictureFrame $editor 'reading'
    $reading=Wait-Controls $editor @('picture-feedback','picture-zoom-reset')
    $zoom=$reading['picture-zoom-reset'].name
    if($zoom -eq '100%'){throw 'zoom did not change'}
    Wait-PictureRecognition 2 $pixels 1
    $after=Wait-Controls $editor @('picture-undo','picture-zoom-reset','anno-pencil') @('anno-pencil')
    if(!$after['picture-undo'].enabled -or $after['picture-zoom-reset'].name -cne $zoom){
        throw 'browsing state not preserved'
    }
    Wait-Window 'Lexift Next' -Closed
    Save-PictureFrame $editor 'complete'
    Send-Key $editor 90 17
    Wait-PictureTimeline $editor '336 × 192 px' $true $true
    Send-Key $editor 89 17
    Wait-PictureTimeline $editor '336 × 192 px' $true $false

    $script:stage="$tag/close-busy"
    Invoke-Control $editor 'picture-ocr'
    Wait-PictureRecognitionStart 3
    Close-PictureRecognitionEditor $editor
    Wait-PictureRecognition 3 $pixels 1 -NoCopy
    if([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero){throw 'late result after close'}
    if((Read-PictureRaster 'fixture.png').rgba -cne $baseline.rgba){throw 'source file changed'}
}

function Test-PictureRecognitionPin {
    $script:stage="$tag/orientation"
    $pin=Wait-ImagePin 256 448
    Wait-TestFocus
    if((Read-PictureRaster 'fixture.png').rgba -cne $fixtureRaster.rgba){throw 'rotated sample changed'}
    Invoke-PinChoice @('direction','horizontal')
    Invoke-PinChoice @('direction','right')
    [void](Wait-ImagePin 448 256)
    Invoke-PinChoice @('window','opacity','opacity-80')
    Invoke-PinChoice @('zoom','zoom-50')
    [void](Wait-ImagePin 224 128)
    Invoke-PinChoice @('window','lock')
    $menu=Open-ImageMenu
    $tree=Wait-Controls $menu @('picture-menu-ocr','picture-menu-ocr-view','picture-menu-zoom','picture-menu-direction')
    if($tree['picture-menu-zoom'].enabled -or $tree['picture-menu-direction'].enabled -or
       !$tree['picture-menu-ocr'].enabled){throw 'locked recognition availability'}
    Save-PictureFrame $menu 'menu'
    Invoke-Control $menu 'picture-menu-ocr'
    Wait-Window $popupTitle -Closed
    Wait-PictureRecognition 1 $baseline 1
    Wait-TestFocus
    $tip=Wait-VisiblePin 'Lexift Next'
    $tree=Wait-Controls $tip @('tip-status')
    if($tree['tip-status'].name -cne $(if($zh){'已复制纯文本'}else{'Plain text copied'})){throw 'incorrect recognition feedback'}
    Save-PictureFrame $tip 'copied'
    Wait-Window 'Lexift Next' -Closed
    if((Wait-ImagePin 224 128) -ne $pin){throw 'recognition resized pin'}
    $script:stage="$tag/locked-gray"
    $gray=Get-GrayRecognitionReference
    if($gray.rgba -ceq $baseline.rgba){throw 'gray reference missing colored markers'}
    Invoke-PinChoice @('color','gray')
    Invoke-PinChoice @('ocr')
    Wait-PictureRecognition 2 $gray 2
    Wait-TestFocus
    Wait-Window 'Lexift Next' -Closed
    Invoke-PinChoice @('color','reset')
    Invoke-PinChoice @('window','lock')
    Invoke-PinChoice @('zoom','zoom-100')
    [void](Wait-ImagePin 448 256)

    $script:stage="$tag/crop"
    Open-PinEditor
    [void](Wait-PictureReady $pin '448 × 256 px')
    Invoke-Control $pin 'picture-crop'
    $canvas=(Wait-Controls $pin @('picture-stage','picture-crop-apply'))['picture-stage']
    $box=[Desktop]::Client($app.Id,$pin)
    $x=[int]($box.Left+$canvas.x+$canvas.width/2)-224
    $y=[int]($box.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Drag($app.Id,$pin,$x,$y,36,0)
    Invoke-Control $pin 'picture-crop-apply'
    Wait-Absent $pin @('picture-crop-apply')
    $dims=(Wait-Controls $pin @('picture-dimensions'))['picture-dimensions'].name
    if($dims -notmatch '^(\d+) × 256 px$'){throw 'orientation changed crop axis'}
    $width=[int]$Matches[1]
    if([Math]::Abs($width-412) -gt 2){throw 'wrong confirmed crop'}
    $part=Read-PictureRaster 'upright.png' (448-$width)
    Add-PictureRecognitionMark $pin -PinMode
    $script:stage="$tag/edit"
    Send-Key $pin 121 16
    $menu=Wait-Window $popupTitle
    [void](Wait-Controls $menu @('picture-menu-done','picture-menu-ocr'))
    Invoke-Control $menu 'picture-menu-ocr'
    Wait-Window $popupTitle -Closed
    Wait-PictureRecognition 3 $part 3
    Wait-Window 'Lexift Next' -Closed
    [void](Wait-Controls $pin @('picture-done','anno-pencil','picture-undo') @('anno-pencil'))
    Invoke-Control $pin 'picture-done'
    [void](Wait-ImagePin $width 256)
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
}

function Test-PictureRecognitionPair {
    $script:stage="$tag/owners"
    $a=$pin=Wait-ImagePin 448 256
    Wait-TestFocus
    $firstDisplay=$display
    Invoke-PinChoice @('color','invert')
    Invoke-PinChoice @('copy')
    $first=Read-PictureRaster 'copied.png'
    if($first.rgba -ceq $baseline.rgba){throw 'missing first image color transform'}
    Wait-Window 'Lexift Next' -Closed
    $display=@($displays|Where-Object Dpi -ne $dpiValue)[0]
    [Desktop]::Move(($display.Work.Left+154),($display.Work.Top+102))
    Invoke-PictureAction 'pin.image' 'pin image'
    $all=Wait-ImageSet 2
    $b=@($all|Where-Object {$_ -ne $a})[0]
    $shape=Wait-Sibling $b 448 256
    Wait-TestFocus
    if([Desktop]::GetDpiForWindow($b) -ne $display.Dpi){
        [Pin]::Across($app.Id,$b,$source.Window,($shape.Left+120),($shape.Top+82),
            ($display.Work.Left+215),($display.Work.Top+230))
    }
    if([Desktop]::GetDpiForWindow($b) -ne $display.Dpi){throw 'second image outside display'}
    $secondDisplay=$display
    $display=$firstDisplay
    $script:stage="$tag/replace"
    Invoke-PinChoice @('ocr')
    Wait-PictureRecognitionStart 1
    [void](Wait-Controls $a @('picture-pin-reading'))
    Save-PictureFrame $a 'pending'
    Invoke-PinPointer 'drag'
    [void](Wait-Controls $a @('picture-pin-reading'))
    $display=$secondDisplay
    $pin=$b
    Invoke-PinChoice @('ocr')
    Wait-PictureRecognitionStart 2
    Wait-PictureRecognition 1 $first 0 -NoCopy
    Wait-Absent $a @('picture-pin-reading')
    [void](Wait-Controls $b @('picture-pin-reading'))
    Invoke-PinPointer 'right'
    $menu=Wait-Window $popupTitle
    $rows=Wait-Controls $menu @('picture-menu-cancel-ocr','picture-menu-zoom','picture-menu-window','picture-menu-close')
    foreach($missing in 'ocr','copy','edit','direction','color'){
        if($rows.ContainsKey("picture-menu-$missing")){throw 'busy menu exposed a conflicting action'}
    }
    Save-PictureFrame $menu 'pending-menu'
    # Keep the menu open as the owner completes. An action formerly at
    # index zero may not silently point at another command on repaint.
    Wait-PictureRecognition 2 $baseline 1
    Wait-Window $popupTitle -Closed
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    if((Wait-ImageSet 2).Count -ne 2){throw 'recognition closed a sibling'}

    $script:stage="$tag/cancel-menu"
    Invoke-PinChoice @('ocr')
    Wait-PictureRecognitionStart 3
    Invoke-PinPointer 'right'
    $menu=Wait-Window $popupTitle
    Invoke-Control $menu 'picture-menu-cancel-ocr'
    Wait-Window $popupTitle -Closed
    Wait-PictureRecognition 3 $baseline 1 -NoCopy
    Wait-TestFocus
    if([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero){throw 'late notification'}
    Invoke-PinChoice @('close')
    $display=$firstDisplay
    $pin=$a
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
}

function Test-PictureRecognitionOwnership {
    $script:stage="$tag/start"
    $pin=Wait-ImagePin 448 256
    Wait-TestFocus
    Invoke-PinChoice @('ocr')
    Wait-PictureRecognitionStart 1
    Wait-TestFocus
    [void](Wait-Controls $pin @('picture-pin-reading'))
    $script:stage="$tag/retire"
    if ($suite -eq 'ocrFocus') {
        # The panel is owned by the same host. It is neither the original
        # foreground nor the requesting pin's temporary menu.
        $panel=Open-HotPanel
        if ([Desktop]::GetForegroundWindow() -ne $panel) {throw 'OCR owner changed'}
        Write-Record 'checks.jsonl' @{test=$stage;ready=1;panel=$true;same_process=$true}
        Wait-PictureRecognition 1 $baseline 0 -NoCopy
        Wait-Absent $pin @('picture-pin-reading')
        [void](Wait-Controls $panel @('panel-search','app.settings'))
        if ([Desktop]::GetForegroundWindow() -ne $panel) {throw 'OCR owner changed'}
        Send-Key $panel 27
        Wait-Window 'Lexift Next' -Closed
        Wait-TestFocus
        if ((Wait-ImagePin 448 256) -ne $pin) {throw 'OCR owner changed'}
    } else {
        Invoke-PinPointer 'right'
        $menu=Wait-Window $popupTitle
        [void](Wait-Controls $menu @('picture-menu-cancel-ocr','picture-menu-close'))
        Invoke-Control $menu 'picture-menu-close'
        Wait-Window $popupTitle -Closed
        Wait-Window $pinTitle -Closed
        $timer=[Diagnostics.Stopwatch]::StartNew()
        while ([Desktop]::Alive($app.Id,$pin) -or [Desktop]::Alive($app.Id,$menu)) {
            if ($timer.ElapsedMilliseconds -gt 1800){throw 'OCR menu did not release'}
            [Threading.Thread]::Sleep(20)
        }
        Write-Record 'checks.jsonl' @{test=$stage;ready=1;owner_retired=$true;menu_retired=$true}
        Invoke-PictureAction 'pin.image' 'pin image'
        $pin=Wait-ImagePin 448 256
        Wait-TestFocus
        Wait-PictureRecognition 1 $baseline 0 -NoCopy
    }

    $script:stage="$tag/retry"
    if ([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero) {throw 'OCR retry did not settle'}
    Invoke-PinChoice @('ocr')
    Wait-PictureRecognitionStart 2
    if ($suite -eq 'ocrFocus') {
        . (Join-Path $PSScriptRoot 'import-guard.ps1')
        $script:stage="$tag/recognizing-import"
        Confirm-PictureFixture
        [void](Wait-Controls $pin @('picture-pin-reading'))
        Invoke-ImportConflictPanel $source.Window $zh 'image.open'
        if ([Desktop]::Find($app.Id,$editorTitle) -ne [IntPtr]::Zero -or
            (Wait-ImagePin 448 256) -ne $pin) {throw 'OCR owner changed'}
        [void](Wait-Controls $pin @('picture-pin-reading'))
        Wait-Window 'Lexift Next' -Closed
        $script:stage="$tag/retry"
    }
    Wait-PictureRecognition 2 $baseline 1
    Wait-TestFocus
    $notice=Wait-VisiblePin 'Lexift Next'
    $done=Wait-Controls $notice @('tip-status')
    if ($done['tip-status'].name -cne $(if($zh){'已复制纯文本'}else{'Plain text copied'})) {
        throw 'OCR retry did not settle'
    }
    Wait-Window 'Lexift Next' -Closed
    Wait-Absent $pin @('picture-pin-reading')
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
}

function Test-PictureRecognitionLines {
    $script:stage="$tag/whole"
    $expectedText="Morning light`n本地识别"
    Send-Key $resultWindow 65 17
    Test-ResultCopy $expectedText
    $script:stage="$tag/keyboard-forward"
    Send-Key $resultWindow 36 17
    for ($i=0;$i -lt 16;++$i) {Send-Key $resultWindow 39 16}
    Test-ResultCopy "Morning light`n本地"
    $script:stage="$tag/keyboard-reverse"
    Send-Key $resultWindow 35 17
    for ($i=0;$i -lt 7;++$i) {Send-Key $resultWindow 37 16}
    Test-ResultCopy "ht`n本地识别"
    Save-PictureFrame $resultWindow 'reverse'

    $script:stage="$tag/mouse-up"
    $control=(Wait-ResultControls @('ocr-text'))['ocr-text']
    $body=$control.bounds
    $viewport=[Desktop]::Client($app.Id,$resultWindow)
    $actual=[Desktop]::GetDpiForWindow($resultWindow)
    $factor=$actual/96.0
    if (!$control.enabled -or $actual -ne $dpiValue -or $body.Left -lt $viewport.Left -or
        $body.Top -lt $viewport.Top -or $body.Bottom -gt $viewport.Bottom+1 -or
        $body.Right -gt $viewport.Right+1 -or $body.Height -lt 54*$factor -or $body.Width -lt 220*$factor) {
        throw 'unexpected result placement'
    }
    $left=[int]$body.Left+1
    $top=[int]($body.Top+13*$factor)
    $dx=[int](175*$factor)
    $dy=[int](25*$factor)
    [Desktop]::Drag($app.Id,$resultWindow,($left+$dx),($top+$dy),(-$dx),(-$dy))
    [void](Wait-ResultControls @('ocr-copy-selection'))
    Test-ResultCopy $expectedText 'ocr-copy-selection'
    Save-PictureFrame $resultWindow 'mouse'
    Confirm-PictureFixture
    if ([Native]::Inspect((Join-Path $directory 'capture-text.sha256'),$false) -or
        [Desktop]::Find($app.Id,$pinTitle) -ne [IntPtr]::Zero -or
        [Desktop]::GetForegroundWindow() -ne $resultWindow) {throw 'result owner changed'}
    Write-Record 'checks.jsonl' @{test='mixed-lines';case=$tag;dpi=$actual;source_closed=$true;
        whole=$true;forward=$true;reverse=$true;mouse_up=$true;actual_clipboard=$false}
}

function Test-PictureRecognitionView {
    $script:stage="$tag/view"
    $pin=Wait-ImagePin 448 256
    Wait-TestFocus
    $shape=[Desktop]::Client($app.Id,$pin)
    [Pin]::Across($app.Id,$pin,$source.Window,($shape.Left+116),($shape.Top+71),
        ($display.Work.Left+136),($display.Work.Top+98))
    Invoke-PinChoice @('ocr-view')
    Wait-PictureRecognition 1 $baseline 0 -NoCopy
    $resultTitle=if($zh){'Lexift Next · 识别结果'}else{'Lexift Next · Recognized text'}
    $resultWindow=Wait-VisiblePin $resultTitle
    Wait-TestFocus
    [void](Wait-ResultControls @('ocr-text','ocr-copy-all','ocr-close'))
    if([Native]::Inspect((Join-Path $directory 'ocr-copy.sha256'),$false)){throw 'view copied immediately'}
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    Wait-TestFocus
    [void](Wait-ResultControls @('ocr-text','ocr-copy-all','ocr-close'))
    Save-PictureFrame $resultWindow 'independent'
    Invoke-ResultControl 'ocr-text'
    if ($suite -eq 'ocrLines') {
        Test-PictureRecognitionLines
    } else {
        Send-Key $resultWindow 65 17
        Test-ResultCopy 'Morning light'
    }
    Send-Key $resultWindow 27
    Wait-Window $resultTitle -Closed
}

function Test-LongImageRecognition([IntPtr]$Editor,[string]$Dimensions) {
    $script:stage="$tag/recognition-baseline"
    [void](Wait-PictureReady $Editor $Dimensions)
    Invoke-Control $Editor 'picture-copy'
    $pixels=Read-PictureRaster 'copied.png'
    if("$($pixels.width) × $($pixels.height) px" -cne $Dimensions){throw 'long editor output mismatch'}
    [void](Wait-PictureReady $Editor $Dimensions)
    Wait-Window 'Lexift Next' -Closed
    Add-PictureRecognitionMark $Editor
    $script:stage="$tag/recognition-edit"
    Invoke-Control $Editor 'picture-ocr'
    Wait-PictureRecognition 1 $pixels 1 "Morning light`nEvening sky"
    Wait-Window 'Lexift Next' -Closed
    [void](Wait-Controls $Editor @('anno-pencil','picture-undo') @('anno-pencil'))
    Save-PictureFrame $Editor 'recognized'
    Send-Key $Editor 90 17
    Wait-PictureTimeline $Editor $Dimensions $false $true
    Send-Key $Editor 89 17
    Wait-PictureTimeline $Editor $Dimensions $true $false
    [void](Wait-Controls $Editor @('anno-pencil','picture-undo'))
    Close-PictureRecognitionEditor $Editor
}

function Test-PictureRecognitionInput {
    $script:stage="$tag/text-field"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '448 × 256 px')
    Invoke-Control $editor 'picture-annotate'
    Invoke-Control $editor 'anno-text'
    $tree=Wait-Controls $editor @('anno-text','picture-stage')
    $canvas=$tree['picture-stage']
    $box=[Desktop]::Client($app.Id,$editor)
    $x=[int]($box.Left+$canvas.x+$canvas.width/2)
    $y=[int]($box.Top+$canvas.y+$canvas.height/2)
    [Threading.Thread]::Sleep(580)
    [Desktop]::Click($app.Id,$editor,($x-185),($y-96))
    $fields=Wait-Controls $editor @('picture-text-input','picture-ocr')
    if(!$fields['picture-text-input'].focused){throw 'text input not focused'}
    [Desktop]::Unicode($app.Id,$editor,'示例 A13')
    Save-PictureFrame $editor 'text-open'
    Invoke-Control $editor 'picture-ocr'
    Wait-Absent $editor @('picture-text-input')
    Wait-PictureRecognition 1 $baseline 1
    Wait-Window 'Lexift Next' -Closed
    $tree=Wait-PictureReady $editor '448 × 256 px'
    if(!$tree['picture-undo'].enabled){throw 'recognition did not commit text'}

    $script:stage="$tag/parameter"
    Invoke-Control $editor 'anno-pencil'
    Invoke-Control $editor 'anno-prop-width'
    [void](Wait-Controls $editor @('anno-value','anno-apply'))
    Invoke-Control $editor 'anno-value'
    Send-Key $editor 65 17
    [Desktop]::Unicode($app.Id,$editor,'9')
    Save-PictureFrame $editor 'width-open'
    Invoke-Control $editor 'picture-ocr'
    Wait-Absent $editor @('anno-value')
    Wait-PictureRecognition 2 $baseline 2
    Wait-Window 'Lexift Next' -Closed
    [void](Wait-Controls $editor @('anno-pencil','picture-stage') @('anno-pencil'))
    [Desktop]::Drag($app.Id,$editor,($x-77),($y+60),152,0)
    Save-PictureFrame $editor 'committed'
    Invoke-Control $editor 'picture-copy'
    $raster=Read-PictureRaster 'copied.png'
    if($raster.rgba -ceq $baseline.rgba -or $raster.width -ne 448 -or $raster.height -ne 256){
        throw 'output omitted committed annotations'
    }
    $image=[Bitmap]::new((Join-Path $directory 'copied.png'))
    try {
        $glyph=0
        foreach($row in 24..72){
            foreach($column in 30..154){
                if(Test-RedSample ($image.GetPixel($column,$row))){++$glyph}
            }
        }
        $widths=@(foreach($column in 189..255){
            $red=0
            foreach($row in 174..202){
                if(Test-RedSample ($image.GetPixel($column,$row))){++$red}
            }
            $red
        }) | Sort-Object
        Write-Record 'checks.jsonl' @{test=$stage;glyph_red=$glyph;columns=$widths.Count;minimum=$widths[0];maximum=$widths[-1]}
        if($glyph -lt 100 -or $widths[0] -lt 8 -or $widths[-1] -gt 10){throw 'committed text or width not rendered'}
    } finally {$image.Dispose()}
    Wait-Window 'Lexift Next' -Closed
    Close-PictureRecognitionEditor $editor
}

function Test-PictureRecognitionExit {
    $script:stage="$tag/mixed"
    $first=$pin=Wait-ImagePin 448 256
    Wait-TestFocus
    Invoke-PinChoice @('hide')
    Wait-Window $pinTitle -Closed
    if(![Desktop]::Alive($app.Id,$first)){throw 'hidden image was destroyed'}
    Assert-PinEdges -Hidden
    $edges=@($heldEdges)

    Invoke-PictureAction 'pin.image' 'pin image'
    $second=$pin=Wait-ImagePin 448 256
    Wait-TestFocus
    Invoke-PinChoice @('window','passthrough')
    Wait-Window 'Lexift Next' -Closed
    if(![Pin]::Transparent($app.Id,$second)){throw 'expected a passive transparent image'}
    Assert-PinEdges
    $edges+=@($heldEdges)
    Invoke-PictureAction 'pin.image' 'pin image'
    $visible=Wait-ImageSet 2
    $third=$pin=@($visible|Where-Object {$_ -ne $second})[0]
    Wait-TestFocus
    Assert-PinEdges
    $edges+=@($heldEdges)

    $script:stage="$tag/exit-active"
    $processId=$app.Id
    Invoke-PinChoice @('ocr')
    Wait-PictureRecognitionStart 1
    [void](Wait-Controls $pin @('picture-pin-reading'))
    $elapsed=[Diagnostics.Stopwatch]::StartNew()
    Quit-FromPanel
    if([Native]::Inspect($directory,$true) -cne $key){throw 'changed image fixture'}
    foreach($owned in @($first,$second,$third)+$edges){
        if([Desktop]::Alive($processId,$owned)){throw 'owner or edge survived shutdown'}
    }
    if([Native]::Inspect((Join-Path $directory 'capture-text.sha256'),$false)){throw 'copy completed after quit'}
    Write-Record 'checks.jsonl' @{test=$stage;closed_owners=3;closed_edges=$edges.Count;while_reading=$true;copied=$false;elapsed_ms=$elapsed.ElapsedMilliseconds}
}

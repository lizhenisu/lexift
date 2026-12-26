# Production clipboard output in an isolated Q guest. Only numeric checks
# and boolean observations may cross the VM boundary.
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Coexist
using namespace System.Drawing
using namespace System.Drawing.Imaging

function Get-ScenePixels([Bitmap]$Image) {
    $width=[GuestScene]::Width
    $height=[GuestScene]::Height
    if ($Image.Width -ne $width -or $Image.Height -ne $height) {throw 'decoded extent'}
    $area=[Rectangle]::new(0,0,$width,$height)
    $locked=$Image.LockBits($area,[ImageLockMode]::ReadOnly,[PixelFormat]::Format32bppArgb)
    try {return ,([GuestScene]::Pixels($locked.Scan0,$locked.Stride))}
    finally {$Image.UnlockBits($locked)}
}

function Read-SceneReference([bool]$Layers) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $image=[Bitmap]::new([GuestScene]::Width,[GuestScene]::Height,[PixelFormat]::Format32bppArgb)
    try {
        do {
            [Threading.Thread]::Sleep(50)
            if ([Desktop]::DwmFlush() -ne 0) {throw 'compositor unavailable'}
            $draw=[Graphics]::FromImage($image)
            try {
                $dc=$draw.GetHdc()
                try {$source.Capture($dc)}
                finally {$draw.ReleaseHdc($dc)}
            } finally {$draw.Dispose()}
            $pixels=Get-ScenePixels $image
            if ([GuestScene]::Scene($pixels,$Layers)) {return ,$pixels}
        } while ($clock.ElapsedMilliseconds -lt 3200)
        throw 'unexpected desktop composition'
    } finally {$image.Dispose()}
}

function Confirm-SceneImage {
    $source.ReadImage($app.Id)
    $stream=[IO.MemoryStream]::new($source.Png,$false)
    try {
        $copy=[Bitmap]::new($stream,$false)
        try {
            if ($copy.RawFormat.Guid -ne [ImageFormat]::Png.Guid) {throw 'not PNG'}
            $decoded=Get-ScenePixels $copy
            [GuestScene]::Compare($reference,$decoded,$source.Dib)
        } finally {$copy.Dispose()}
    } finally {$stream.Dispose()}
    if (!$source.Unchanged()) {throw 'image superseded'}
}

function Test-GuestScene {
    $script:stage='scene-start'
    $display=@([Desktop]::Displays())
    if ($display.Count -ne 1 -or !$display[0].Primary -or $display[0].Dpi -ne 96 -or
        $display[0].Work.Left -ne 0 -or $display[0].Work.Top -ne 0 -or
        $display[0].Work.Width -lt 800 -or $display[0].Work.Height -lt 540) {throw 'guest display'}
    Set-TestFocus
    $source.CheckBlank()
    foreach ($key in 32,83) {
        if (![Source]::Free(1,$key)) {throw 'busy shortcut'}
    }
    $script:app=[Diagnostics.Process]::new()
    $start=$app.StartInfo
    $start.FileName=$exe
    $start.WorkingDirectory=$qadir
    $start.WindowStyle='Hidden'
    $start.CreateNoWindow=$true
    $start.UseShellExecute=$false
    foreach($param in '--en','--background'){$start.ArgumentList.Add($param)}
    if (!$app.Start()) {throw 'ordinary launch'}
    foreach ($key in 32,83) {Wait-KeyState $key $false}
    if ($app.MainModule.FileName -ine $exe) {throw 'unexpected application'}
    # Give the separate first-run hint its full lifetime.
    [Threading.Thread]::Sleep(5800)
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    $script:stage='scene-reference'
    $source.ShowLayers()
    $reference=Read-SceneReference $true
    $source.CheckBlank()
    Write-LabSignal 'paired' @{action='composite';dpi=96;windows=4;covered=1;alpha=128;pixels=$reference.Length;empty=$true}
    $script:stage='scene-freeze'
    $left=[GuestScene]::Left
    $top=[GuestScene]::Top
    [Desktop]::Move(($left+6),($top+6))
    [Desktop]::Key($PID,$source.Window,83,18)
    $title='Lexift Next · Screenshot'
    $overlay=Wait-Window $title
    [void](Wait-Controls $overlay @('capture-rectangle'))
    if ([Desktop]::GetDpiForWindow($overlay) -ne 96) {throw 'wrong monitor'}
    $source.HideLayers()
    [Desktop]::Drag($app.Id,$overlay,$left,$top,([GuestScene]::Width-1),([GuestScene]::Height-1))
    $items=Wait-Controls $overlay @('capture-size','anno-save','anno-copy','anno-ocr')
    if ($items['capture-size'].name -cne '384 × 224') {throw 'selection size'}
    $source.CheckBlank()
    Write-LabSignal 'paired' @{action='freeze';width=384;height=224;hidden_after=3;empty=$true}
    $script:stage='scene-copy'
    Invoke-Control $overlay 'anno-copy'
    Wait-Window $title -Closed
    Wait-TestFocus
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::Alive($app.Id,$overlay)) {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 3200) {throw 'capture not destroyed'}
        [Threading.Thread]::Sleep(30)
    }
    [void](Read-SceneReference $false)
    $script:stage='scene-formats'
    Confirm-SceneImage
    Write-LabSignal 'paired' @{action='formats';png=$true;dibv5=$true;equal=$reference.Length;opaque=$true;
        changed_desktop=$true;returned=$true;released=$true}
    $script:stage='scene-preview'
    $panel=Open-HotPanel
    $map=Wait-Controls $panel @('panel-search','clipboard-context.preview','clipboard-image.save-png')
    if (!$map['panel-search'].focused -or $map.ContainsKey('panel-preview')) {throw 'early preview'}
    Send-Key $panel 9
    $map=Wait-Controls $panel @('panel-search','panel-preview')
    if (!$map['panel-search'].focused -or !$map['panel-preview'].name.Contains('384 × 224')) {throw 'image metadata'}
    Send-Key $panel 27
    Wait-Absent $panel @('panel-preview')
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    if (!$source.Unchanged()) {throw 'preview replaced image'}
    Write-LabSignal 'paired' @{action='image-preview';lazy=$true;dimensions=$true;focus=$true;unchanged=$true}
    $script:stage='scene-retire'
    Quit-FromPanel
    Wait-KeyState 83 $true
    if (!$source.Unchanged()) {throw 'exit replaced image'}
    Write-LabSignal 'paired' @{action='retired';keys=2;unchanged=$true;exited=$true}
}

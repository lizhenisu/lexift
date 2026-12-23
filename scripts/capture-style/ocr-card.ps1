using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

# Independent GDI+ readback of the generated white text card. A 5 px
# radius clips the paper. The optional default white border adds 50 px
# on all sides and is already baked into the new pin/history source.
function Read-StyledOcrPixels([byte[]]$Reference,[int]$Width,[int]$Height,[ValidateSet(0,50)][int]$Pad) {
    if ($Width -lt 128 -or $Height -lt 32 -or $Width -gt 620 -or $Height -gt 180 -or
        $Reference.Length -ne $Width*$Height*4){throw 'wrong reference bounds'}
    $w=$Width+2*$Pad
    $h=$Height+2*$Pad
    $radius=$Pad+5
    $bitmap=Read-Frame 'capture-copy.png' $w $h
    try {
        $rgba=[byte[]]::new($w*$h*4)
        $pos=$clear=$partial=0
        for ($y=0;$y -lt $h;$y++){
            $dy=[Math]::Min($y,($h-1-$y))
            for ($x=0;$x -lt $w;$x++){
                $dx=[Math]::Min($x,($w-1-$x))
                $alpha=255
                if ($dx -lt $radius -and $dy -lt $radius){
                    $coverage=0
                    foreach ($ix in 1,3,5,7){
                        $a=8*($radius-$dx)-$ix
                        foreach ($iy in 1,3,5,7){
                            $b=8*($radius-$dy)-$iy
                            if ($a*$a+$b*$b -le 64*$radius*$radius){++$coverage}
                        }
                    }
                    $alpha=[Math]::Floor((255*$coverage+8)/16)
                }
                if ($alpha -eq 0){
                    ++$clear
                    $red=$green=$blue=0
                } elseif ($dx -lt $Pad -or $dy -lt $Pad){
                    $red=$green=$blue=255
                } else {
                    $i=(($y-$Pad)*$Width+$x-$Pad)*4
                    $red=$Reference[$i]
                    $green=$Reference[$i+1]
                    $blue=$Reference[$i+2]
                }
                if ($alpha -gt 0 -and $alpha -lt 255){++$partial}
                $pixel=$bitmap.GetPixel($x,$y)
                if ($pixel.R -ne $red -or $pixel.G -ne $green -or $pixel.B -ne $blue -or $pixel.A -ne $alpha){
                    throw 'incorrect styled text or corner pixels'
                }
                $rgba[$pos++]=$pixel.R
                $rgba[$pos++]=$pixel.G
                $rgba[$pos++]=$pixel.B
                $rgba[$pos++]=$pixel.A
            }
        }
        if (!$clear -or !$partial){throw 'missing rounded edge'}
        Write-Record 'pixels.jsonl' @{test=$stage;count=$w*$h;channels=4;clear=$clear;fringe=$partial;radius=5;padding=$Pad}
        return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($rgba))
    } finally {$bitmap.Dispose()}
}

function Invoke-CardOcrMenu([IntPtr]$PinWindow,[switch]$View) {
    Assert-OcrProfile
    if ($app.HasExited -or $desktopSource.Process.HasExited -or $desktopSource.Pid -ne $desktopSource.Process.Id -or
        $desktopSource.Foreground -ne [IntPtr]$desktopSource.Current.Hwnd -or
        [Desktop]::Find($app.Id,$pinTitle) -ne $PinWindow -or [Desktop]::GetDpiForWindow($PinWindow) -ne $scale){
        throw 'unexpected recognition pin'
    }
    $box=[Desktop]::Client($app.Id,$PinWindow)
    if ($box.Width -ne $line.Width -or $box.Height -ne $line.Height -or !$display.Work.Contains($box)){
        throw 'recognition pin bounds'
    }
    [Pin]::RightFromCard($app.Id,$PinWindow,$desktopSource.Process,$desktopSource.Foreground,
        ($box.Left+$box.Width/2),($box.Top+$box.Height/2))
    $menu=Wait-Window $popupTitle
    $tree=Wait-Controls $menu @('picture-menu-ocr','picture-menu-ocr-view')
    if (!$tree['picture-menu-ocr'].enabled -or !$tree['picture-menu-ocr-view'].enabled -or
        !$display.Work.Contains([Desktop]::Client($app.Id,$menu))){throw 'inaccessible recognition menu'}
    $action=if ($View){'picture-menu-ocr-view'}else{'picture-menu-ocr'}
    Invoke-Control $menu $action
    Wait-Window $popupTitle -Closed
}

function Assert-CardOcrEvents([int]$Count) {
    Assert-OcrProfile
    Assert-OcrPath $receipt $directory
    if ([IO.FileInfo]::new($receipt).Length -gt 1600){throw 'recognition event limit'}
    $events=@([IO.File]::ReadAllLines($receipt)|ForEach-Object {$_|ConvertFrom-Json})
    if ($events.Count -ne $Count){throw 'duplicate or missing recognition event'}
    for ($i=0;$i -lt $Count;$i++){
        $event=$events[$i]
        $match=$event.rgba -ieq $pixels -and $event.width -eq $line.Width -and $event.height -eq $line.Height
        Write-Record 'checks.jsonl' @{test=$stage;event=$i+1;copy=$event.copied;rgba_equal=$match;
            width=$event.width;height=$event.height;flattened=($OcrStyle -eq 'Border')}
        if (!$match -or $event.copied -ne ($i -ne 1)){throw 'wrong recognition source or destination'}
    }
}

function Test-StyledRecognition {
    $scenario="ocr-$OcrStyle"
    $script:stage="$scale-$scenario-reference"
    $historyTitle=if ($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $editorTitle=if ($Language -eq 'zh'){'Lexift Next · 图片编辑器'}else{'Lexift Next · Image editor'}
    $popupTitle=if ($Language -eq 'zh'){'Lexift Next · 贴图菜单'}else{'Lexift Next · Pin menu'}
    $resultsTitle=if ($Language -eq 'zh'){'Lexift Next · 识别结果'}else{'Lexift Next · Recognized text'}
    $display=$displays|Where-Object Dpi -eq $scale|Select-Object -First 1
    $receipt=Join-Path $directory 'picture-ocr.jsonl'
    $proof=Join-Path $directory 'capture-text.sha256'
    $imagePath=Join-Path $directory 'capture-copy.png'
    Assert-OcrPackages -Base
    foreach ($leaf in 'history-fixture','picture-ocr-ready','picture-ocr-delay','picture-ocr.jsonl',
        'capture-text.sha256','ocr-copy.sha256','capture-copy.png'){
        if ([Native]::Inspect((Join-Path $directory $leaf),$false)){throw 'fixture output already exists'}
    }
    $pair=Open-Screen $scale
    $card=$desktopSource.Current
    $label=$card.TextRect
    $firstSize="$($label.Width) × $($label.Height)"
    Select-Block $pair ($label.X-$card.X) ($label.Y-$card.Y) $label.Width $label.Height
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    $reference=Read-OcrSourcePixels $label.Width $label.Height -Bytes
    $raw=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($reference))
    $old=[Native]::Inspect($imagePath,$false)
    $pair=Open-Screen $scale
    $script:hw=$pair.main
    Select-Block $pair ($label.X-$card.X) ($label.Y-$card.Y) $label.Width $label.Height
    $pad=0
    if ($OcrStyle -eq 'Border'){
        $pad=50
        Invoke-Style 'style-toggle'
        Invoke-Style 'style-border'
    }
    Invoke-Style 'style-radius'
    [void](Wait-Style 'style-level')
    foreach ($step in 1..5){Send-Key $hw 39}
    if ((Wait-Style 'capture-size').name -cne $firstSize){throw 'rounding changed the original capture area'}
    $script:stage="$scale-$scenario-published"
    Send-Key $hw 84 17
    Wait-RegionClosed $pair
    if ([Native]::Inspect($imagePath,$false) -ceq $old){throw 'pin did not publish the new image'}
    $published=Read-StyledOcrPixels $reference $label.Width $label.Height $pad
    if ($published -ceq $raw){throw 'rounding was not applied'}
    $imageHash=[Native]::Hash($imagePath)
    $line=@{Width=$label.Width+2*$pad;Height=$label.Height+2*$pad}
    $pixels=if ($pad){$published}else{$raw}
    $expectedText=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData(
        [Text.Encoding]::UTF8.GetBytes($desktopSource.Text)))
    $pin=[Desktop]::Find($app.Id,$pinTitle)
    if ($pin -eq [IntPtr]::Zero -or ![Pin]::Passive($app.Id,$pin)){throw 'passive pin missing'}
    $script:stage="$scale-$scenario-direct"
    $initial=Get-ScreenReceipts
    if ($initial.direct.id -or $initial.result.id){throw 'pinning copied text'}
    Invoke-CardOcrMenu $pin
    Wait-ScreenText $initial.direct $desktopSource.Text
    Assert-ScreenUnchanged $initial.result
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or [Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){
            throw 'pin recognition changed focus'
        }
        $tip=[Desktop]::Find($app.Id,'Lexift Next')
        if ($tip -ne [IntPtr]::Zero){break}
        [Threading.Thread]::Sleep(20)
    } while ($clock.ElapsedMilliseconds -lt 3500)
    if ($tip -eq [IntPtr]::Zero){throw 'missing copy status'}
    $message=if ($Language -eq 'zh'){'已复制纯文本'}else{'Plain text copied'}
    if ((Wait-Controls $tip @('tip-status'))['tip-status'].name -cne $message){throw 'incorrect copy status'}
    Wait-Window 'Lexift Next' -Closed
    Assert-CardOcrEvents 1
    if ([Desktop]::Find($app.Id,$resultsTitle) -ne [IntPtr]::Zero){throw 'direct copy opened a result'}
    $script:stage="$scale-$scenario-view"
    $before=Get-ScreenReceipts
    Invoke-CardOcrMenu $pin -View
    Test-ScreenResult $desktopSource.Foreground $scale $before -ClosePin $pin
    Assert-CardOcrEvents 2
    $script:stage="$scale-$scenario-history"
    $fixture=[IO.Path]::GetFullPath((Join-Path $root 'target/platform-check/release/examples/freeze.exe'))
    Assert-OcrPath ([IO.Path]::GetDirectoryName($fixture)) (Join-Path $root 'target/platform-check') -Directory
    if ([IO.File]::GetAttributes($fixture) -band [IO.FileAttributes]::ReparsePoint){throw 'unexpected source link'}
    [StyleTestSource]::Lower($desktopSource.Process,$fixture,$desktopSource.Foreground,[IntPtr[]]$desktopSource.Displays.Hwnd)
    $rows=Open-OcrHistory $firstSize
    $history=$hw
    Invoke-Style 'images-edit'
    $editor=Wait-Window $editorTitle
    if ([Desktop]::Owned($app.Id,$history)){
        [Desktop]::Close($app.Id,$history)
        Wait-Window $historyTitle -Closed
    }
    [Desktop]::Place($app.Id,$editor,$display,952,644)
    $view=Get-HistoryEditorState
    if ($view['picture-dimensions'].name -cne "$($line.Width) × $($line.Height) px"){
        throw 'incorrect reopened dimensions'
    }
    $result=Get-ScreenReceipt 'ocr-copy.sha256'
    Invoke-HistoryRecognition 3
    Assert-CardOcrEvents 3
    Assert-ScreenUnchanged $result
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    $script:stage="$scale-$scenario-unchanged"
    $after=Open-OcrHistory $firstSize
    if ($rows.Count -ne 2 -or $after.Count -ne 2 -or $rows[0] -cne $after[0] -or $rows[1] -cne $after[1] -or
        [Native]::Hash($imagePath) -cne $imageHash){throw 'recognition altered history or pin image'}
    Send-Key $hw 27
    Wait-Window $historyTitle -Closed
    Write-Record 'checks.jsonl' @{test=$stage;history_entries=2;pin_closed=$true;image_preserved=$true;copies=2;views=1}
}

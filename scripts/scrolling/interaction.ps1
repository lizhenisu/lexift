using namespace Lexift.Appearance
using namespace Lexift.ScrollTests

function Assert-ScrollCard([IntPtr]$Window) {
    Confirm-PictureFixture
    if ($desktopSource.Closed -or $desktopSource.Process.HasExited -or
        $desktopSource.Process.Id -ne $desktopSource.Pid -or $card.Dpi -ne $scale -or
        [IntPtr]$card.Hwnd -ne $Window -or $desktopSource.Foreground -ne $Window -or
        ![Desktop]::Owned($desktopSource.Pid,$Window) -or [Desktop]::GetDpiForWindow($Window) -ne $scale){
        throw 'scroll input card changed'
    }
    $client=[Desktop]::Client($desktopSource.Pid,$Window)
    if ($client.Left -ne $card.X -or $client.Top -ne $card.Y -or
        $client.Width -ne $card.Width -or $client.Height -ne $card.Height -or
        $client.Width -lt 1050 -or $client.Height -lt 720){throw 'scroll card bounds changed'}
}

function Assert-ScrollExclusions {
    [Wheel]::Excluded($bar,$app.Id)
    [Wheel]::Excluded($preview,$app.Id)
    if ([Wheel]::Visible($app.Id,$guideTitle,$true) -ne 2 -or
        [Wheel]::Visible($app.Id,$previewTitle,$true) -ne 1 -or
        [Wheel]::Visible($app.Id,$scrollTitle,$true) -ne 1){throw 'unexpected scrolling overlays'}
}

function Test-ScrollPointer([IntPtr]$Window) {
    Assert-ScrollCard $Window
    Assert-ScrollExclusions
    $before=Read-WheelTicks
    $proc=$desktopSource.Process
    $proc.StandardInput.WriteLine("pointer $scale begin")
    $armed=Read-OcrSourceReply $proc
    if (!$armed.Ok){throw 'pointer probe was not armed'}
    try {
        [Desktop]::Click($desktopSource.Pid,$Window,($card.X+808),($card.Y+527))
        [Threading.Thread]::Sleep(140)
        if ([Desktop]::GetForegroundWindow() -ne $Window){throw 'guide intercepted click'}
        Assert-ScrollCard $Window
        [Desktop]::Drag($desktopSource.Pid,$Window,($card.X+820),($card.Y+503),36,34)
        [Wheel]::Step($Window,$desktopSource.Pid,$horizontal)
        [void](Wait-WheelTicks ($before+40))
        Wait-ScrollSize 40
        [Threading.Thread]::Sleep(380)
        Wait-ScrollSize 40
    } finally {
        if (!$proc.HasExited){
            $proc.StandardInput.WriteLine("pointer $scale finish")
            $receipt=Read-OcrSourceReply $proc
            Write-Record 'checks.jsonl' @{stage=$stage;sequence=$receipt.Sequence;downs=$receipt.Downs;
                ups=$receipt.Ups;held_moves=$receipt.DragMoves;wheels=$receipt.Wheels;
                horizontal_delta=$receipt.Horizontal;vertical_delta=$receipt.Vertical}
        }
    }
    Assert-ScrollCard $Window
    Assert-ScrollExclusions
    $v=if ($horizontal){0}else{-40}
    $h=if ($horizontal){40}else{0}
    if (!$receipt.Ok -or !$receipt.Sequence -or $receipt.Downs -ne 2 -or $receipt.Ups -ne 2 -or
        $receipt.DragMoves -lt 1 -or $receipt.Wheels -ne 1 -or $receipt.Vertical -ne $v -or
        $receipt.Horizontal -ne $h -or (Read-WheelTicks) -ne ($before+40) -or
        [Desktop]::GetForegroundWindow() -ne $Window){throw 'wrong pointer recipient, order or wheel delta'}
}

function Assert-ScrollRow([int]$Width) {
    $ids=@('drag','clear','axis','auto','pause','crop','edit','ocr','pin','save','options','copy','close') |
        ForEach-Object {"capture-scroll-$_"}
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $bar $ids
        $box=[Desktop]::Client($app.Id,$bar)
        $edge=0
        $top=$tree[$ids[0]].y
        $valid=$box.Width -eq $display.Scale($Width) -and $display.Work.Contains($box) -and
            [Desktop]::GetDpiForWindow($bar) -eq $scale
        foreach ($id in $ids) {
            $item=$tree[$id]
            if (!$item.name -or $item.x -lt $edge -or $item.y -lt 0 -or [Math]::Abs($item.y-$top) -gt 1 -or
                $item.width -lt $display.Scale(24) -or $item.height -lt $display.Scale(24) -or
                $item.x+$item.width -gt $box.Width -or $item.y+$item.height -gt $box.Height){
                $valid=$false
            }
            $edge=$item.x+$item.width
        }
        if ($valid -and $tree['capture-scroll-copy'].enabled){
            Write-Record 'checks.jsonl' @{stage=$stage;controls=$ids.Count;min_dip=24;width_dip=$Width;excluded=4}
            return $tree['capture-scroll-drag']
        }
        [Threading.Thread]::Sleep(32)
    } while ($timer.ElapsedMilliseconds -lt 3400)
    throw 'scroll toolbar clipped, missing labels or overlapping'
}

function Test-ScrollToolbar([switch]$Narrow) {
    $script:stage="$tag/toolbar"
    Assert-ScrollCard $desktopSource.Foreground
    Assert-ScrollExclusions
    $width=if ($Narrow){394}else{488}
    if ($Narrow){
        # Constrain the existing owned client only. Never change display modes.
        [Desktop]::Place($app.Id,$bar,$display,$width,78)
        [void][Desktop]::DwmFlush()
    }
    $move=Assert-ScrollRow $width
    $origin=[Desktop]::Client($app.Id,$bar)
    if (!$Narrow){
        $dy=if ($origin.Bottom -le $card.Y+340){165}else{-165}
        [Desktop]::Drag($app.Id,$bar,($origin.Left+$move.x+$move.width/2),($origin.Top+$move.y+$move.height/2),0,$dy)
        $new=[Desktop]::Client($app.Id,$bar)
        $overlapX=[Math]::Min($new.Right,($card.X+1050))-[Math]::Max($new.Left,($card.X+600))
        $overlapY=[Math]::Min($new.Bottom,($card.Y+720))-[Math]::Max($new.Top,($card.Y+340))
        Write-Record 'checks.jsonl' @{stage=$stage;physical_dx=$new.Left-$origin.Left;physical_dy=$new.Top-$origin.Top;
            overlap_width=$overlapX;overlap_height=$overlapY}
        if ([Math]::Abs($new.Top-$origin.Top-$dy) -gt 3 -or [Math]::Abs($new.Left-$origin.Left) -gt 3 -or
            $overlapX -le 0 -or $overlapY -le 0){throw 'toolbar did not move over the captured area'}
    } else {$new=$origin}
    Assert-ScrollExclusions
    Show-Document 302
    Wait-ScrollSize 62
    [void](Assert-ScrollRow $width)
    Assert-ScrollExclusions
    if (![Desktop]::Client($app.Id,$bar).Equals($new)){throw 'toolbar moved with progress'}
    if ($Narrow){
        $script:stage="$tag/copy"
        Invoke-Control $bar 'capture-scroll-copy'
        Wait-Window $scrollTitle -Closed
        Assert-Output 'scroll-copy' 240 302
    } else {Copy-Scroll 240 302}
}

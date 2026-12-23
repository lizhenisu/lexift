using namespace Lexift.Appearance
using namespace Lexift.Installation

if ($Check -or $Case -in 'history-ocr','history-static','history-ink-edit'){
    Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;

public static class StyleTestSource {
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    // Only lower the exact full-screen source process started by this script.
    // The source's own activate command later raises both cards for R recall.
    public static void Lower(Process source, string executable, IntPtr active, IntPtr[] windows) {
        if (source.HasExited || !string.Equals(source.MainModule.FileName, executable,
            StringComparison.OrdinalIgnoreCase) || windows.Length != 2 || windows[0] == windows[1] ||
            GetForegroundWindow() != active || Array.IndexOf(windows, active) < 0)
            throw new InvalidOperationException("invalid source process");
        foreach (var h in windows) {
            if (source.HasExited || GetWindowThreadProcessId(h, out var id) == 0 || id != source.Id ||
                !SetWindowPos(h, new IntPtr(-2), 0, 0, 0, 0, 0x13))
                throw new InvalidOperationException("invalid source window");
        }
    }
}
'@
}

function Read-OcrSourcePixels([int]$Width,[int]$Height,[switch]$Bytes){
    if ($Width -lt 128 -or $Height -lt 32 -or $Width -gt 620 -or $Height -gt 180){throw 'unexpected label bounds'}
    $bitmap=Read-Frame 'capture-copy.png' $Width $Height
    try {
        $rgba=[byte[]]::new($Width*$Height*4)
        $cursor=0
        $ink=0
        $paper=0
        for($y=0;$y -lt $Height;$y++){
            for($x=0;$x -lt $Width;$x++){
                $pixel=$bitmap.GetPixel($x,$y)
                if ($pixel.A -ne 255){throw 'unexpected nonopaque source'}
                $rgba[$cursor++]=$pixel.R
                $rgba[$cursor++]=$pixel.G
                $rgba[$cursor++]=$pixel.B
                $rgba[$cursor++]=$pixel.A
                if ($pixel.R -lt 30 -and $pixel.G -lt 30 -and $pixel.B -lt 30){++$ink}
                if ($pixel.R -gt 250 -and $pixel.G -gt 250 -and $pixel.B -gt 250){++$paper}
            }
        }
        if ($ink -lt 180 -or $paper -lt $Width*$Height*0.6){throw 'missing captured text or paper'}
        if ($Bytes){return ,$rgba}
        return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($rgba))
    }finally{$bitmap.Dispose()}
}

function Open-OcrHistory([string]$FirstSize='360 × 184') {
    Assert-OcrProfile
    Set-TestFocus
    [Desktop]::Move(($card.X+240),($card.Y+160))
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $script:hw=Wait-Window $historyTitle
    [void](Wait-Style 'images-edit')
    $rows=@($lastTree.Keys|Where-Object {$_ -match '^images-row-\d+$'})
    $size="$($line.Width) × $($line.Height)"
    if ($rows.Count -ne 2 -or $rows -notcontains 'images-row-1' -or $rows -notcontains 'images-row-2' -or
        !$lastTree['images-row-2'].name.Contains($size) -or !$lastTree['images-row-1'].name.Contains($FirstSize)){
        throw 'unexpected screenshot history after recognition'
    }
    return @($lastTree['images-row-2'].name,$lastTree['images-row-1'].name)
}

function Get-HistoryEditorState([switch]$Busy){
    Assert-OcrProfile
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or [Desktop]::GetForegroundWindow() -ne $editor -or
            ![Desktop]::Owned($app.Id,$editor)){throw 'editor dismissed or replaced'}
        $tree=Wait-Controls $editor @('picture-ocr','picture-undo','picture-redo','picture-stage','picture-zoom-reset','picture-dimensions')
        if ($tree['picture-ocr'].enabled -ne $Busy.IsPresent){return $tree}
        [Threading.Thread]::Sleep(20)
    }while($timer.ElapsedMilliseconds -lt 3600)
    throw 'recognition state did not settle'
}

function Assert-HistoryEditorState($Expected){
    $tree=Get-HistoryEditorState
    foreach ($id in 'picture-dimensions','picture-zoom-reset'){
        if ($Expected[$id].name -cne $tree[$id].name){throw 'recognition changed the image or zoom'}
    }
    foreach ($id in 'picture-undo','picture-redo'){
        if ($Expected[$id].enabled -ne $tree[$id].enabled){throw 'recognition changed editing history'}
    }
    foreach ($field in 'x','y','width','height'){
        if ($Expected['picture-stage'][$field] -ne $tree['picture-stage'][$field]){throw 'viewport changed'}
    }
}

function Invoke-HistoryRecognition([int]$Index){
    $script:stage="$scale-reopened-recognize-$Index"
    $before=Get-HistoryEditorState
    $oldProof=[Lexift.Installation.Native]::Inspect($proof,$false)
    if ($before['picture-undo'].enabled -ne ($Index -eq 2) -or $before['picture-redo'].enabled){
        throw 'wrong initial editor state'
    }
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Invoke-Control $editor 'picture-ocr'
    do {
        Assert-OcrProfile
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 13500){throw 'no completed recognition'}
        [Threading.Thread]::Sleep(35)
        if (![Lexift.Installation.Native]::Inspect($receipt,$false) -or
            ![Lexift.Installation.Native]::Inspect($proof,$false)){continue}
        if ([IO.FileInfo]::new($receipt).Length -gt 1200){throw 'multiple recognition results'}
        $lines=[IO.File]::ReadAllLines($receipt)
        if ($lines.Length -ge $Index){break}
    }while($true)
    Assert-HistoryEditorState $before
    [Threading.Thread]::Sleep(230)
    $lines=[IO.File]::ReadAllLines($receipt)
    if ($lines.Length -ne $Index){throw 'unexpected recognition count'}
    $event=$lines[-1]|ConvertFrom-Json
    if (!$event.copied -or $event.rgba -ine $pixels -or $event.width -ne $line.Width -or
        $event.height -ne $line.Height){throw 'recognition used different input pixels'}
    if ([Lexift.Installation.Native]::Inspect($proof,$false) -ceq $oldProof -or [IO.FileInfo]::new($proof).Length -ne 64 -or
        [IO.File]::ReadAllText($proof) -ine $expectedText){throw 'unexpected recognition text'}
    if ([IO.Path]::Exists((Join-Path $directory 'history-fixture'))){throw 'unexpected seeded history'}
    $copies=@($lines|ForEach-Object {$_|ConvertFrom-Json}|Where-Object copied).Count
    Write-Record 'checks.jsonl' @{test=$stage;copies=$copies;input_pixels=$line.Width*$line.Height;text_match=$true
        annotated=($Index -eq 2);dimensions_preserved=$true;viewport_preserved=$true;ms=$timer.ElapsedMilliseconds}
}

function Assert-CancelledHistoryRecognition {
    $script:stage="$scale-history-recognition-cancel"
    $before=Get-HistoryEditorState
    $published=[Lexift.Installation.Native]::Inspect($proof,$false)
    $version=[IO.File]::GetLastWriteTimeUtc($proof)
    $guard=Join-Path $directory 'picture-ocr-delay'
    $ready=Join-Path $directory 'picture-ocr-ready'
    $file=[IO.File]::Open($guard,'CreateNew','Write','None')
    try {$file.Write([Text.Encoding]::ASCII.GetBytes('browse'))}finally{$file.Dispose()}
    Assert-OcrPath $guard $directory
    Invoke-Control $editor 'picture-ocr'
    $delay=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($delay.ElapsedMilliseconds -gt 2150 -or $app.HasExited){throw 'worker did not enter the controlled delay'}
        [Threading.Thread]::Sleep(16)
    }until([Lexift.Installation.Native]::Inspect($ready,$false) -and [IO.FileInfo]::new($ready).Length -eq 1)
    $busy=Get-HistoryEditorState -Busy
    if (!$busy['picture-zoom-in'].enabled -or $busy['picture-undo'].enabled){throw 'editing or navigation policy incorrect'}
    # Observe a single gesture. A cached UIA snapshot may still show the
    # previous scale. OCR must remain active throughout the observations.
    $watch=[Diagnostics.Stopwatch]::StartNew()
    Invoke-Control $editor 'picture-zoom-in'
    $reads=0
    do {
        $active=Get-HistoryEditorState -Busy
        $reads++
        if ($busy['picture-zoom-reset'].name -cne $active['picture-zoom-reset'].name){break}
        [Threading.Thread]::Sleep(16)
    } while ($watch.ElapsedMilliseconds -lt 750)
    $zoomed=$busy['picture-zoom-reset'].name -cne $active['picture-zoom-reset'].name
    Write-Record 'zoom.jsonl' @{dpi=$scale;busy=$true;changed=$zoomed;reads=$reads;elapsed_ms=$watch.ElapsedMilliseconds}
    if (!$zoomed -or $before['picture-zoom-reset'].name -cne $busy['picture-zoom-reset'].name) {
        throw 'navigation ignored while recognizing'
    }
    $before['picture-zoom-reset'].name=$active['picture-zoom-reset'].name
    Send-Key $editor 27
    Assert-HistoryEditorState $before
    [Threading.Thread]::Sleep(4450)
    Assert-HistoryEditorState $before
    Assert-OcrPath $receipt $directory
    if ([IO.FileInfo]::new($receipt).Length -gt 1600){throw 'extra recognition responses'}
    $events=@([IO.File]::ReadAllLines($receipt)|ForEach-Object {$_|ConvertFrom-Json})
    $copies=@($events|Where-Object copied)
    if ($events.Count -ne 3 -or $copies.Count -ne 2 -or $events[-1].copied -ne $false -or [IO.FileInfo]::new($ready).Length -ne 1 -or
        [Lexift.Installation.Native]::Inspect($proof,$false) -cne $published -or
        [IO.File]::GetLastWriteTimeUtc($proof) -ne $version -or [IO.File]::ReadAllText($proof) -ine $expectedText){
        throw 'cancelled recognition reached the copy target'
    }
    Write-Record 'checks.jsonl' @{test=$stage;cancelled=$true;worker_reached=$true;reported=($events.Count -eq 3);copies=2;zoom=$true}
}

function Test-HistoryRecognition {
    $scenario='history-ocr'
    $script:stage="$scale-seed-history"
    $historyTitle=if ($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $editorTitle=if ($Language -eq 'zh'){'Lexift Next · 图片编辑器'}else{'Lexift Next · Image editor'}
    $receipt=Join-Path $directory 'picture-ocr.jsonl'
    $proof=Join-Path $directory 'capture-text.sha256'
    foreach ($leaf in 'history-fixture','picture-ocr-ready','picture-ocr-delay','picture-ocr.jsonl','capture-text.sha256','capture-copy.png'){
        if ([IO.Path]::Exists((Join-Path $directory $leaf))){throw 'pre-existing fixture output'}
    }
    Assert-OcrPackages -Base
    # Record two real selections so R can distinguish a genuine older entry
    # from an extra selection incorrectly inserted by editor recognition.
    $pair=Open-Screen $scale
    Select-Block $pair 338 232 360 184
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 360 184
    try {Assert-Frame $image $desktopSource.Current.Color} finally {$image.Dispose()}
    $script:stage="$scale-history-ocr-input"
    $pair=Open-Screen $scale
    $card=$desktopSource.Current
    $line=$card.TextRect
    Select-Block $pair ($line.X-$card.X) ($line.Y-$card.Y) $line.Width $line.Height
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    $pixels=Read-OcrSourcePixels $line.Width $line.Height
    $original=[Lexift.Installation.Native]::Hash((Join-Path $directory 'capture-copy.png'))
    $expectedText=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData(
        [Text.Encoding]::UTF8.GetBytes($desktopSource.Text)))
    $script:stage="$scale-history-ocr-open"
    $fixture=[IO.Path]::GetFullPath((Join-Path $root 'target/platform-check/release/examples/freeze.exe'))
    # Cargo hard-links its example executable. Check its directory and the
    # exact live module separately, retaining the single-link profile guard.
    Assert-OcrPath ([IO.Path]::GetDirectoryName($fixture)) (Join-Path $root 'target/platform-check') -Directory
    if ([IO.File]::GetAttributes($fixture) -band [IO.FileAttributes]::ReparsePoint){throw 'unexpected source link'}
    [StyleTestSource]::Lower($desktopSource.Process,$fixture,$desktopSource.Foreground,[IntPtr[]]$desktopSource.Displays.Hwnd)
    $rows=Open-OcrHistory
    $history=$hw
    Save-Client $history "$scale-history-ocr-initial"|Out-Null
    Invoke-Style 'images-edit'
    $editor=Wait-Window $editorTitle
    if ([Desktop]::Owned($app.Id,$history)){
        [Desktop]::Close($app.Id,$history)
        Wait-Window $historyTitle -Closed
    }
    $display=$displays|Where-Object Dpi -eq $scale|Select-Object -First 1
    [Desktop]::Place($app.Id,$editor,$display,952,644)
    $view=Get-HistoryEditorState
    if ($view['picture-dimensions'].name -cne "$($line.Width) × $($line.Height) px"){
        throw 'wrong restored editor dimensions'
    }
    Save-Client $editor "$scale-reopened-plain"|Out-Null
    Invoke-HistoryRecognition 1

    $script:stage="$scale-history-ocr-ink"
    Invoke-Control $editor 'picture-zoom-in'
    Invoke-Control $editor 'picture-annotate'
    $controls=Wait-Controls $editor @('picture-stage','anno-rectangle')
    if (!$controls['anno-rectangle'].selected){Invoke-Control $editor 'anno-rectangle'}
    $box=[Desktop]::Client($app.Id,$editor)
    $canvas=(Wait-Controls $editor @('picture-stage'))['picture-stage']
    $x=[int]($box.Left+$canvas.x+$canvas.width/2)
    $y=[int]($box.Top+$canvas.y+$canvas.height/2)
    [Desktop]::Drag($app.Id,$editor,($x-49),($y-24),98,48)
    Invoke-Control $editor 'picture-annotate'
    [Threading.Thread]::Sleep(220)
    Save-Client $editor "$scale-reopened-ink"|Out-Null
    Invoke-HistoryRecognition 2
    Assert-CancelledHistoryRecognition
    $script:stage="$scale-history-ocr-undo"
    Invoke-Control $editor 'picture-undo'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $view=Get-HistoryEditorState
        if (!$view['picture-undo'].enabled -and $view['picture-redo'].enabled){break}
        if ($timer.ElapsedMilliseconds -gt 2000){
            Save-Client $editor "$scale-undo-failure" | Out-Null
            Write-Record 'checks.jsonl' @{test=$stage;undo=$view['picture-undo'].enabled;redo=$view['picture-redo'].enabled}
            throw 'undo no longer targets the stroke'
        }
        [Threading.Thread]::Sleep(35)
    }while($true)
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    $script:stage="$scale-history-ocr-final"
    $after=Open-OcrHistory
    if ($rows.Count -ne 2 -or $after.Count -ne 2 -or $rows[0] -cne $after[0] -or $rows[1] -cne $after[1]){
        throw 'image history changed after OCR'
    }
    Send-Key $hw 27
    Wait-Window $historyTitle -Closed
    $pair=Open-Screen $scale
    Send-Key $pair.main 82
    Wait-Switch $pair "$($line.Width) × $($line.Height)"
    Send-Key $pair.main 82
    Wait-Switch $pair '360 × 184'
    Send-Key $pair.main 27
    Wait-RegionClosed $pair
    if ([Lexift.Installation.Native]::Hash((Join-Path $directory 'capture-copy.png')) -cne $original){
        throw 'recognition overwrote the original image output'
    }
    Write-Record 'checks.jsonl' @{test=$stage;history_entries=2;region_entries=2;undo_preserved=$true;image_preserved=$true}
}

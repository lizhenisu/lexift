using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace System.Drawing

function Lower-StaticCards {
    Assert-OcrProfile
    if ($session -ne $app.Id -or $app.HasExited -or $desktopSource.Closed -or
        [IO.Path]::Exists((Join-Path $directory 'history-fixture'))){throw 'invalid history session'}
    Set-OcrSourceForeground $desktopSource -Dpi $scale
    $binary=[IO.Path]::GetFullPath((Join-Path $root 'target/platform-check/release/examples/freeze.exe'))
    [StyleTestSource]::Lower($desktopSource.Process,$binary,$desktopSource.Foreground,[IntPtr[]]$desktopSource.Displays.Hwnd)
}

function Test-StaticInkExclusion {
    # A non-annotation topmost surface must still abort guarded readback.
    Set-SourcePalette 0
    Set-OcrSourceForeground $desktopSource -Dpi $scale
    foreach ($item in $desktopSource.Displays) {
        $id=[IntPtr]$item.Hwnd
        [Desktop]::EnsureClear($desktopSource.Pid,$id,[Desktop]::Client($desktopSource.Pid,$id))
    }
    try { Test-InkSave $scale }
    catch {
        $save=[Desktop]::Find($app.Id,$saveTitle)
        $front=[Desktop]::GetForegroundWindow()
        Write-Record 'checks.jsonl' @{test="$scale-static-save-failure";opened=($save -ne [IntPtr]::Zero)
            application_active=[Desktop]::Owned($app.Id,$front);source_active=($front -eq $desktopSource.Foreground)
            hint=([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero)}
        throw
    }
    Assert-OcrPath $inkProof.file $directory
    $inkProof.digest=[Lexift.Installation.Native]::Hash($inkProof.file)
    Lower-StaticCards
    Confirm-EmptyImageHistory $scale
    Write-Record 'checks.jsonl' @{test="$scale-ink-order";after_ocr=$InkAfterOcr.IsPresent
        text_present=[IO.File]::Exists((Join-Path $directory 'capture-text.sha256'))}
}

function Test-StaticExclusions {
    $SceneProof=$false
    $script:stage="$scale-static-empty"
    Lower-StaticCards
    Confirm-EmptyImageHistory $scale
    $inkProof=@{file=(Join-Path $directory "saved-$scale.png");digest=$null}
    if (!$InkAfterOcr){Test-StaticInkExclusion}
    $script:stage="$scale-static-sample"
    Set-SourcePalette 0
    $pair=Open-ShapeSource
    $color=$desktopSource.Current.Color
    Send-Key $pair.main 67
    Wait-RegionClosed $pair
    $receipt=Join-Path $directory 'capture-text.sha256'
    Assert-OcrPath $receipt $directory
    $expected=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($color)))
    if ([IO.File]::ReadAllText($receipt) -ine $expected){throw 'sample did not use the controlled color'}
    Lower-StaticCards
    Confirm-EmptyImageHistory $scale
    $script:stage="$scale-static-recognition"
    Assert-OcrPackages -Base
    $pair=Open-ShapeSource
    $screen=$desktopSource.Current
    $line=$screen.TextRect
    Select-Block $pair ($line.X-$screen.X) ($line.Y-$screen.Y) $line.Width $line.Height
    Send-Key $pair.main 67 16
    Wait-RegionClosed $pair
    Assert-OcrPath $receipt $directory
    $text=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($desktopSource.Text)))
    if ($text -ceq $expected -or [IO.File]::ReadAllText($receipt) -ine $text){
        throw 'controlled screen recognition did not return the expected text'
    }
    Wait-Window 'Lexift Next' -Closed
    Lower-StaticCards
    Confirm-EmptyImageHistory $scale
    if ($InkAfterOcr){Test-StaticInkExclusion}
    $script:stage="$scale-static-exclusions"
    if (!$inkProof.digest -or [Native]::Hash($inkProof.file) -cne $inkProof.digest -or
        [IO.Path]::Exists((Join-Path $directory 'capture-copy.png'))){
        throw 'unexpected image output during the negative controls'
    }
    Write-Record 'checks.jsonl' @{test=$stage;sample=$expected;ocr=$text;recognition_pixels=($line.Width*$line.Height)
        ink_saved=$true;ink_cancelled=$true;empty_before=$true;empty_after_color=$true;empty_after_ocr=$true
        empty_after_ink=$true;observations=16;clipboard=$false}
}

function Open-StaticImages([int]$Width) {
    Assert-OcrProfile
    if ($session -ne $app.Id -or $app.HasExited -or [IO.Path]::Exists((Join-Path $directory 'history-fixture')) -or
        [Desktop]::Find($app.Id,$historyTitle) -ne [IntPtr]::Zero){throw 'unexpected existing history'}
    Set-TestFocus
    [Desktop]::Move(($display.Work.Left+230),($display.Work.Top+160))
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $script:hw=Wait-Window $historyTitle
    $tree=Wait-Controls $hw @('images-preview','images-edit','images-save','images-title')
    $ids=@($tree.Keys|Where-Object {$_ -cmatch '^images-row-\d+$'}|Sort-Object {$tree[$_].y})
    $label=if ($Language -ceq 'zh'){'截图'}else{'Screenshot'}
    if ($ids.Count -ne 2 -or !$tree[$ids[0]].selected -or $tree[$ids[1]].selected -or
        $tree[$ids[0]].offscreen -or $tree[$ids[1]].offscreen -or
        !$tree[$ids[0]].name.StartsWith("$label · $Width × 260 · ",[StringComparison]::Ordinal) -or
        !$tree[$ids[1]].name.StartsWith("$label · 360 × 184 · ",[StringComparison]::Ordinal) -or
        ($origins.Count -and ($origins -join '/') -cne ($ids -join '/'))){throw 'static image history origin changed'}
    return $ids
}

function Confirm-StaticRectangle([Bitmap]$Image) {
    # The desktop ink fixture draws a different, larger shape. Check this
    # exact rectangle in physical image coordinates with a separate oracle.
    $solid=[ColorTranslator]::FromHtml($paint).ToArgb()
    $count=0
    for ($y=0;$y -lt 260;++$y){
        for ($x=0;$x -lt 428;++$x){
            $pixel=$Image.GetPixel($x,$y)
            if ($pixel.ToArgb() -eq $solid){continue}
            if ($pixel.A -ne 255 -or $x -lt 148 -or $x -gt 280 -or $y -lt 94 -or $y -gt 166 -or
                ($x -gt 168 -and $x -lt 260 -and $y -gt 114 -and $y -lt 146)){
                throw 'unexpected pixel outside the rectangle stroke'
            }
            ++$count
        }
    }
    if ($count -lt 600 -or $count -gt 3000){throw 'incorrect static rectangle coverage'}
    Write-Record 'checks.jsonl' @{test=$stage;ink=$count;extent=@(428,260);decoder='GDI+'}
}

function Wait-StaticSize([string]$Id,[string]$Size) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-OcrProfile
        if ($app.HasExited -or [Desktop]::GetForegroundWindow() -ne $editor -or
            $timer.ElapsedMilliseconds -gt 4000){throw 'static editor state not reached'}
        $tree=Wait-Controls $editor @($Id)
        if ($tree[$Id].name -ceq $Size -and !$tree.ContainsKey('picture-output-cancel')){return}
        [Threading.Thread]::Sleep(28)
    }while($true)
}

function Invoke-StaticEditor([int]$Width) {
    Send-Key $hw 13
    $window=Wait-Window $editorTitle
    $view=Wait-Controls $window @('picture-stage','picture-undo','picture-redo','picture-dimensions')
    if ($view['picture-undo'].enabled -or $view['picture-redo'].enabled -or
        $view['picture-dimensions'].name -cne "$Width × 260 px") {throw 'inherited static history state'}
    [Desktop]::Place($app.Id,$window,$display,960,720)
    Send-Key $window 48 17
    [Threading.Thread]::Sleep(160)
    return $window
}

function Save-StaticHistory([ValidateSet('cut','direct','restored','erased','unchanged')][string]$Phase,[int]$Width) {
    $script:stage="$scale-static-$Phase"
    Assert-OcrProfile
    $leaf="static-$Phase.png"
    $path=Join-Path $directory $leaf
    if ([IO.Path]::Exists($path)){throw 'unexpected static output'}
    $direct=$Phase -in 'direct','unchanged'
    if ($direct) {Invoke-Control $hw 'images-save'}
    else {
        Wait-StaticSize 'picture-dimensions' "$Width × 260 px"
        Send-Key $editor 83 17
    }
    $dialog=Wait-Window $saveTitle
    $fields=Wait-Controls $dialog @('picture-save-name','picture-save-dimensions','picture-save-submit','picture-save-png')
    if ($fields['picture-save-dimensions'].name -cne "$Width × 260 px" -or
        [Desktop]::Alive($app.Id,$hw) -ne $direct){throw 'static output owner or dimensions changed'}
    Invoke-Control $dialog 'picture-save-name'
    Send-Key $dialog 65 17
    [Desktop]::Unicode($app.Id,$dialog,$leaf)
    [Threading.Thread]::Sleep(120)
    Send-Key $dialog 13
    Wait-Window $saveTitle -Closed
    if ($direct) {
        if ((Wait-Window $historyTitle) -ne $hw){throw 'direct save changed the history window'}
        [void](Wait-Style 'images-edit')
        if ($lastTree.ContainsKey('images-error')){throw 'history copy was not accepted'}
    }else{
        if ((Wait-Window $editorTitle) -ne $editor){throw 'static crop editor replaced'}
        Wait-StaticSize 'picture-dimensions' "$Width × 260 px"
    }
    $script:stage="$scale-static-$Phase"
    $decoded=Read-Frame $leaf $Width 260
    $dx=428-$Width
    $plain=$Phase -in 'erased','unchanged'
    try {
        if ($plain) {Assert-Frame $decoded $paint}
        else{
            for($y=0;$y -lt 260;++$y){
                for($x=0;$x -lt $Width;++$x){
                    if ($decoded.GetPixel($x,$y).ToArgb() -ne $marked.GetPixel(($x+$dx),$y).ToArgb()){
                        throw 'annotation or screenshot changed while reopening'
                    }
                }
            }
        }
    } finally {$decoded.Dispose()}
    $files[$leaf]=[Native]::Hash($path)
    Write-Record 'checks.jsonl' @{test=$stage;offset=$dx;extent=@($Width,260);pixels=($Width*260);plain=$plain
        direct=$direct;decoder='GDI+';digest=$files[$leaf]}
}

function Remove-StaticObject {
    $script:stage="$scale-static-edit-object"
    $hw=$editor
    Invoke-Control $editor 'picture-annotate'
    $tools=Wait-Controls $editor @('picture-stage','anno-rectangle','anno-delete')
    if (!$tools['anno-rectangle'].selected){
        Invoke-Control $editor 'anno-rectangle'
        [void](Wait-Controls $editor @('anno-rectangle') @('anno-rectangle'))
    }
    $canvas=$tools['picture-stage']
    $client=[Desktop]::Client($app.Id,$editor)
    $x=[int]($client.Left+$canvas.x+$canvas.width/2)
    $y=[int]($client.Top+$canvas.y+$canvas.height/2)-26
    [Desktop]::Click($app.Id,$editor,$x,$y)
    try { [void](Wait-Style 'anno-delete') }
    catch {
        [void](Save-Client $editor "$scale-static-selection-failure")
        throw
    }
    [void](Save-Client $editor "$scale-static-selected")
    Invoke-Control $editor 'anno-delete'
    [void](Wait-Style 'anno-delete' -Disabled)
    Invoke-Control $editor 'picture-annotate'
    [Threading.Thread]::Sleep(140)
}

function Read-StaticUndo([ValidateSet('plain','unsaved')][string]$Phase) {
    $canvas=(Wait-Controls $editor @('picture-stage'))['picture-stage']
    $x=[int]($canvas.x+$canvas.width/2)-72
    $y=[int]($canvas.y+$canvas.height/2)-46
    [Desktop]::Move(($display.Work.Left+98),($display.Work.Top+78))
    [Threading.Thread]::Sleep(180)
    $stem="$scale-static-view-$Phase"
    $frame=Save-Client $editor $stem
    $same=$frame.CountRegion($paint.TrimStart('#'),5,$x,$y,144,92)
    Write-Record 'checks.jsonl' @{test=$stem;background=$same;area=@($x,$y,144,92)}
    return $same
}

function Test-StaticHistory {
    $session=$app.Id
    $display=$displays|Where-Object Dpi -eq $scale|Select-Object -First 1
    $historyTitle=if($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $editorTitle=if($Language -eq 'zh'){'Lexift Next · 图片编辑器'}else{'Lexift Next · Image editor'}
    Assert-OcrProfile
    foreach ($name in 'history-fixture','capture-copy.png','capture-text.sha256','output.png',"saved-$scale.png") {
        if ([IO.Path]::Exists((Join-Path $directory $name))){throw 'expected new static profile'}
    }
    Test-StaticExclusions
    $script:stage="$scale-static-first"
    $pair=Open-ShapeSource
    Select-Block $pair 100 210 360 184
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    $first=Read-Frame 'capture-copy.png' 360 184
    try {Assert-Frame $first $desktopSource.Current.Color} finally {$first.Dispose()}

    $script:stage="$scale-static-marked"
    Set-SourcePalette 1
    $pair=Open-ShapeSource
    $card=$desktopSource.Current
    $paint=$card.Color
    if ($card.TextRect.X-$card.X -le 560){throw 'annotation overlaps the synthetic text patch'}
    Select-Block $pair 130 160 428 260
    Send-Key $pair.main 49 16
    [void](Wait-Controls $pair.main @('anno-rectangle','anno-copy') @('anno-rectangle'))
    [Desktop]::Drag($app.Id,$pair.main,($card.X+288),($card.Y+264),112,52)
    [Threading.Thread]::Sleep(180)
    $tools=Wait-Controls $pair.main @('anno-undo','anno-copy')
    if (!$tools['anno-undo'].enabled){throw 'rectangle did not commit'}
    Invoke-Control $pair.main 'anno-copy'
    Wait-RegionClosed $pair
    $files=@{}
    $files['capture-copy.png']=[Native]::Hash((Join-Path $directory 'capture-copy.png'))
    $marked=Read-Frame 'capture-copy.png' 428 260
    try {
        Confirm-StaticRectangle $marked
        Lower-StaticCards
        $origins=@()
        $w=428
        foreach ($phase in 'cut','restored','erased'){
            $script:stage="$scale-static-open-$phase"
            $origins=@(Open-StaticImages $w)
            if ($phase -eq 'restored'){Save-StaticHistory 'direct' $w}
            $editor=Invoke-StaticEditor $w
            $script:stage="$scale-static-adjust-$phase"
            if ($phase -eq 'erased') {
                Remove-StaticObject
                Save-StaticHistory 'erased' $w
                $before=Read-StaticUndo 'plain'
                Invoke-Control $editor 'picture-undo'
                [Threading.Thread]::Sleep(175)
                if (!(Wait-Controls $editor @('picture-redo'))['picture-redo'].enabled){
                    throw 'undo unavailable after deleting retained object'
                }
                $after=Read-StaticUndo 'unsaved'
                if ($before -lt 13000 -or $before-$after -lt 250){throw 'undo did not change the actual object'}
            } else {
                Invoke-Control $editor 'picture-crop'
                Wait-StaticSize 'picture-crop-size' "$w × 260"
                if ($phase -eq 'cut'){
                    $canvas=(Wait-Controls $editor @('picture-stage','picture-crop-apply'))['picture-stage']
                    $client=[Desktop]::Client($app.Id,$editor)
                    $x=[int]($client.Left+$canvas.x+$canvas.width/2)-214
                    $y=[int]($client.Top+$canvas.y+$canvas.height/2)
                    [Desktop]::Drag($app.Id,$editor,$x,$y,-62,0)
                    [Threading.Thread]::Sleep(155)
                    Wait-StaticSize 'picture-crop-size' '428 × 260'
                    [Desktop]::Drag($app.Id,$editor,$x,$y,80,0)
                    [Threading.Thread]::Sleep(155)
                    $label=(Wait-Controls $editor @('picture-crop-size'))['picture-crop-size'].name
                    if ($label -cnotmatch '^(\d+) × 260$' -or [Math]::Abs([int]$Matches[1]-348) -gt 2){
                        throw 'wrong leading crop position'
                    }
                    $w=[int]$Matches[1]
                }else{
                    Invoke-Control $editor 'picture-crop-reset'
                    $w=428
                    Wait-StaticSize 'picture-crop-size' '428 × 260'
                }
                [void](Save-Client $editor "$scale-static-draft-$phase")
                Invoke-Control $editor 'picture-crop-apply'
                Save-StaticHistory $phase $w
            }
            [Desktop]::Close($app.Id,$editor)
            if ($phase -eq 'erased'){
                $script:stage="$scale-static-discard"
                Assert-OcrProfile
                $close=Wait-Controls $editor @('picture-modal','picture-save-close')
                $button=if ($close.ContainsKey('picture-discard')){'picture-discard'}else{'dialog-ok'}
                if (!$close.ContainsKey($button) -or !$close[$button].enabled -or
                    $close[$button].name -cnotin 'Discard','放弃更改' -or
                    [Desktop]::GetForegroundWindow() -ne $editor){throw 'unverified discard action'}
                [void](Save-Client $editor $stage)
                Invoke-Control $editor $button
            }
            Wait-Window $editorTitle -Closed
        }
        [void](Open-StaticImages 428)
        Save-StaticHistory 'unchanged' 428
        Send-Key $hw 27
        Wait-Window $historyTitle -Closed
    } finally {$marked.Dispose()}
    # Neither a cropped editor output nor a direct save may alter the two
    # successful screenshot regions or introduce another frozen screen.
    $script:stage="$scale-static-timelines"
    foreach($key in 82,188){
        $pair=Open-ShapeSource
        Invoke-ReplayKey $key '428 × 260'
        Invoke-ReplayKey $key '360 × 184'
        Assert-ReplayBoundary $key '360 × 184'
        Send-Key $pair.main 27
        Wait-RegionClosed $pair
    }
    Assert-OcrProfile
    if ($files.Count -ne 6){throw 'missing static output'}
    foreach($name in $files.Keys){
        if([Native]::Hash((Join-Path $directory $name)) -cne $files[$name]){throw 'earlier screenshot changed'}
    }
    Write-Record 'checks.jsonl' @{test="$scale-static-summary";origins=$origins.Count;negative=($card.X+130 -lt 0 -or $card.Y+160 -lt 0)
        outputs=5;reopened=3;clamped=$true;clean=$true;editable=$true;discarded=$true;unchanged=$true;regions=2;frames=2}
}

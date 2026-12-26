using namespace Lexift.Appearance
using namespace System.Drawing
using namespace System.Windows.Automation

# Operates only on the already verified two-card fixture and isolated PNGs.
function Get-InkPixels([Bitmap]$Image) {
    $rect=[Rectangle]::new(0,0,$Image.Width,$Image.Height)
    $locked=$Image.LockBits($rect,[Imaging.ImageLockMode]::ReadOnly,[Imaging.PixelFormat]::Format32bppArgb)
    try { return [Pixels]::new($locked.Scan0,$locked.Stride,$Image.Width,$Image.Height) }
    finally { $Image.UnlockBits($locked) }
}

function Select-InkFamily([IntPtr]$Window,[string]$Family,[switch]$Verify) {
    Find-InkProperty $Window 'font'
    Invoke-Control $Window 'anno-prop-font'
    $field=Wait-Controls $Window @('anno-value','anno-field-next')
    if(!$field['anno-value'].focused){Invoke-Control $Window 'anno-value'}
    Send-Key $Window 65 17
    [Desktop]::Unicode($app.Id,$Window,$Family)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        [Threading.Thread]::Sleep(60)
        $tree=Read-Controls $Window
        if ($tree.ContainsKey('anno-option-0') -and $tree['anno-option-0'].name -ceq $Family){
            if ($Verify){
                if(!$tree['anno-option-0'].selected){throw 'tool did not remember its exact user choice'}
                Save-Client $Window "$stage-selection"|Out-Null
                Send-Key $Window 27
            } else {
                Invoke-Control $Window 'anno-option-0'
            }
            Wait-Absent $Window @('anno-value')
            return
        }
    } while($clock.ElapsedMilliseconds -lt 2200)
    throw 'exact installed family not available in filtered list'
}

function Test-InkFamilies([int]$Scale) {
    foreach ($phase in 'choose','reopen'){
      foreach ($which in 'text','number','watermark'){
        $script:stage="$Scale-family-$phase-$which"
        $p=New-InkSheet $Scale
        $w=$p.main
        $tool="anno-$which"
        if ($which -eq 'watermark'){
            Send-Key $w 189 16
            [void](Wait-Controls $w @('anno-value') @($tool))
            Send-Key $w 27
            Wait-Absent $w @('anno-value')
        }else{
            Invoke-Control $w $tool
            [void](Wait-Controls $w @('anno-copy') @($tool))
        }
        $family=@{text='Arial';number='Segoe UI';watermark='Times New Roman'}[$which]
        Select-InkFamily $w $family -Verify:($phase -eq 'reopen')
        $image=Complete-Ink $p
        try {Assert-Frame $image $desktopSource.Current.Color} finally {$image.Dispose()}
      }
    }
}

function Set-InkMark([IntPtr]$Window,[int]$Position) {
    Send-Key $Window 189 16
    [void](Wait-Controls $Window @('anno-value','anno-apply') @('anno-watermark'))
    Invoke-Control $Window 'anno-value'
    Send-Key $Window 65 17
    [Desktop]::Unicode($app.Id,$Window,'LX 2026')
    Send-Key $Window 13
    if(!(Wait-Controls $Window @('anno-value'))['anno-value'].focused){throw 'Enter must continue the template'}
    [Desktop]::Unicode($app.Id,$Window,'水印')
    if($Position -eq 0){
        Invoke-Control $Window 'anno-option-0'
        [Threading.Thread]::Sleep(120)
        Save-Client $Window "$stage-template"|Out-Null
    }
    Send-Key $Window 13 17
    Wait-Absent $Window @('anno-value')
    $tree=Wait-Controls $Window @('anno-undo')
    if(!$tree['anno-undo'].enabled){throw 'watermark not committed'}
    Set-InkSwatch $Window '256FE3'
    Find-InkProperty $Window 'strength'
    Set-InkNumber $Window 'strength' 100
    Find-InkProperty $Window 'size'
    if($Position -eq 0){
        Set-InkNumber $Window 'size' 5
        Set-InkNumber $Window 'size' 144
    }
    Set-InkNumber $Window 'size' 28
    Find-InkProperty $Window 'position'
    Set-InkChoice $Window 'position' $Position
    if($Position -eq 4){
        Invoke-InkHistoryStep $Window 'undo'
        Invoke-InkHistoryStep $Window 'redo'
        Find-InkProperty $Window 'template'
        Invoke-Control $Window 'anno-prop-template'
        [void](Wait-Controls $Window @('anno-value'))
        Send-Key $Window 65 17
        Send-Key $Window 8
        Send-Key $Window 27
        Wait-Absent $Window @('anno-value')
    }
}

function Test-InkWatermark([int]$Scale){
    $positions=@(-1,0,1,2,4,6,7,8)
    for($index=-1;$index -lt $positions.Count;$index++){
        $script:stage="$Scale-watermark-$index"
        $p=Open-Screen $Scale
        $card=$desktopSource.Current
        $width=$card.Width-4
        $height=$card.Height-4
        Select-Block $p 2 2 $width $height
        if ($index -ge 0) {Set-InkMark $p.main $index}
        if($index -in 0,4,7){ Save-Client $p.main "$stage-view"|Out-Null }
        Export-MarkDocument $p $width $height
        $image=Read-Frame 'capture-copy.png' $width $height
        try {
            if ($index -lt 0) {continue}
            $pixels=Get-InkPixels $image
            $counts=foreach($i in 0..8){
                $column=$i%3
                $row=[Math]::Floor($i/3)
                $x=[int][Math]::Floor($column*$width/3)
                $y=[int][Math]::Floor($row*$height/3)
                $x2=[int][Math]::Floor(($column+1)*$width/3)
                $y2=[int][Math]::Floor(($row+1)*$height/3)
                $pixels.CountRegion('256FE3',4,$x,$y,($x2-$x),($y2-$y))
            }
            Write-Record 'watermark.jsonl' @{stage=$stage;position=$index;blue=$counts;width=$width;height=$height}
            if($index -eq 0){
                if(@($counts|Where-Object {$_ -gt 4}).Count -lt 6){throw 'tile coverage'}
            }else{
                foreach($i in 0..8){
                    if ($i -eq $positions[$index]){
                        if($counts[$i] -lt 90){throw 'text too faint or misplaced'}
                    }elseif($counts[$i] -gt 0){throw 'mark present in a second tile'}
                }
            }
        }finally{$image.Dispose()}
    }
    Test-MarkClocks $Scale
}

function Set-NumberOption([IntPtr]$Window,[string]$Name,[int]$Value) {
    Find-InkProperty $Window $Name
    if($Name -in 'number','size'){Set-InkNumber $Window $Name $Value}
    else{Set-InkChoice $Window $Name $Value}
}

function Test-InkNumbers([int]$Scale){
    $script:stage="$Scale-number-start"
    $p=New-InkSheet $Scale
    $w=$p.main
    Send-Key $w 52 16
    [void](Wait-Controls $w @('anno-prop-number') @('anno-number'))
    # Before the first scan completes, font-dependent properties are disabled.
    Find-InkProperty $w font
    Set-InkSwatch $w '256FE3'
    Set-NumberOption $w size 17
    for ($i=0;$i -lt 5;$i++){
        $script:stage="$Scale-badge-shape-$i"
        $center=62+119*$i
        if(!$i){
            Draw-Ink $p ($center+61) 58 -61 0
            Invoke-InkHistoryStep $w undo
            if((Wait-Controls $w @('anno-undo'))['anno-undo'].enabled){throw 'drag created more than one undo'}
            Invoke-InkHistoryStep $w redo
        }else{ Click-InkPoint $w $center 58 }
        Set-NumberOption $w shape $i
        Set-NumberOption $w number 8
    }
    for ($i=0;$i -lt 5;$i++){
        $script:stage="$Scale-badge-format-$i"
        Click-InkPoint $w (62+119*$i) 168
        Set-NumberOption $w shape 3
        Set-NumberOption $w format $i
        Set-NumberOption $w number 14
    }
    $script:stage="$Scale-number-restart"
    Send-Key $w 49 16
    Send-Key $w 52 16
    [void](Wait-Controls $w @('anno-prop-number') @('anno-number'))
    Set-NumberOption $w shape 3
    Set-NumberOption $w format 1
    Set-NumberOption $w number 26
    foreach ($x in 62,181,300){Click-InkPoint $w $x 278}
    Set-NumberOption $w number 3
    Click-InkPoint $w 419 278
    Set-NumberOption $w format 0
    $script:stage="$Scale-badge-rows"
    Save-Client $w "$stage-view"|Out-Null
    $image=Complete-Ink $p
    try {
        $bg=[ColorTranslator]::FromHtml($desktopSource.Current.Color).ToArgb()
        $data=@()
        foreach ($y in 58,168,278){
            $digests=[Collections.Generic.HashSet[string]]::new()
            $count=if($y -eq 278){4}else{5}
            for($i=0;$i -lt $count;$i++){
                $x=62+119*$i
                $min=60
                $max=-60
                $raw=[Collections.Generic.List[byte]]::new()
                $ink=0
                for($dy=-49;$dy -le 49;$dy++){
                    for($dx=-52;$dx -le 52;$dx++){
                        $pixel=$image.GetPixel(($x+$dx),($y+$dy))
                        if($pixel.A -ne 255){throw 'sequence lost its background'}
                        if($pixel.ToArgb() -ne $bg){
                            $min=[Math]::Min($min,$dx)
                            $max=[Math]::Max($max,$dx)
                            $ink++
                        }
                        $raw.Add($pixel.R)
                        $raw.Add($pixel.G)
                        $raw.Add($pixel.B)
                    }
                }
                $sig=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($raw.ToArray()))
                $row=@{y=$y;index=$i;min=$min;max=$max;area=$ink;signature=$sig}
                Write-Record 'badges.jsonl' $row
                $data+=$row
                if(!$digests.Add($sig) -or $ink -lt 15 -or $min -le -51 -or $max -ge 51 -or [Math]::Abs($max+$min) -gt 5){
                    throw 'badge missing, duplicated, clipped or not centered'
                }
            }
        }
        if(($data[11].max-$data[11].min) -le ($data[10].max-$data[10].min)){throw 'AA did not grow beyond Z'}
    } finally {$image.Dispose()}
}

function Set-InkTint([IntPtr]$Window,[string]$Property,[string]$Color) {
    Find-InkProperty $Window $Property
    Invoke-Control $Window "anno-prop-$Property"
    Invoke-Control $Window "anno-color-$Color"
    Invoke-Control $Window 'anno-apply'
    Wait-Absent $Window @('anno-value')
}
function Read-InkText([IntPtr]$Window) {
    if(![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window){throw 'caption target mismatch'}
    $condition=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'anno-text-input')
    $field=[AutomationElement]::FromHandle($Window).FindFirst([TreeScope]::Descendants,$condition)
    if(!$field -or !$field.Current.HasKeyboardFocus){throw 'caption no longer focused'}
    $raw=$field.GetCurrentPropertyValue([ValuePattern]::ValueProperty,$true)
    if($raw -isnot [string]){
        $raw=$field.GetCurrentPattern([TextPattern]::Pattern).DocumentRange.GetText(32)
    }
    return $raw.Replace([string][char]13,'')
}

function Wait-InkText([IntPtr]$Window,[string]$Target) {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{
        $text=Read-InkText $Window
        if($text -ceq $Target){return}
        [Threading.Thread]::Sleep(18)
    }while($watch.ElapsedMilliseconds -lt 1400)
    throw 'caption text not acknowledged'
}

function Test-InkOrder([int]$Scale) {
    $script:stage="$Scale-typed-overlay"
    $p=New-InkSheet $Scale
    $w=$p.main
    Invoke-Control $w 'anno-text'
    [void](Wait-Controls $w @('anno-copy') @('anno-text'))
    Find-InkProperty $w 'font'
    for($i=0;$i -lt 12;$i++){
        $script:stage="$Scale-typed-$i"
        Click-InkPoint $w 210 148
        [void](Wait-Controls $w @('anno-text-input','anno-text-editor'))
        $first="Note $i"
        $tail='已确认'
        [Desktop]::Unicode($app.Id,$w,$first)
        # Intentionally no read between the Unicode packets and the key.
        # A command queued later must not overtake a translated WM_CHAR.
        switch($i%3){
            0 {Send-Key $w 13; $expected=$first+[char]10+$tail}
            1 {Send-Key $w 8; $expected=$first.Substring(0,($first.Length-1))+$tail}
            2 {Send-Key $w 65 17; $expected=$tail}
        }
        [Desktop]::Unicode($app.Id,$w,$tail)
        $watch=[Diagnostics.Stopwatch]::StartNew()
        do{
            $value=Read-InkText $w
            if($value -ceq $expected){break}
            [Threading.Thread]::Sleep(18)
        }while($watch.ElapsedMilliseconds -lt 1000)
        $match=$value -ceq $expected
        Write-Record 'lines.jsonl' @{stage=$stage;length=$value.Length;lineBreak=$value.IndexOf([char]10);exact=$match}
        if(!$match){throw 'editing command overtook preceding text'}
        Send-Key $w 27
        Wait-Absent $w @('anno-text-input')
    }
    $script:stage="$Scale-typed-dismiss"
    $image=Complete-Ink $p -Original
    try{Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
}

function Test-InkCaption([int]$Scale){
    $script:stage="$Scale-caption-new"
    $p=New-InkSheet $Scale
    $w=$p.main
    Send-Key $w 52 16
    [void](Wait-Controls $w @('anno-prop-number') @('anno-number'))
    # Before the first scan completes, font-dependent properties are disabled.
    Find-InkProperty $w font
    Set-InkSwatch $w '256FE3'
    Set-NumberOption $w size 20
    Set-NumberOption $w shape 0
    Click-InkPoint $w 102 165
    Find-InkProperty $w caption
    Invoke-Control $w 'anno-prop-caption'
    $field=Wait-Controls $w @('anno-text-input','anno-text-editor')
    if(!$field['anno-text-input'].focused){throw 'caption input not focused'}
    [Desktop]::Unicode($app.Id,$w,'Review')
    if(!$Burst){Wait-InkText $w 'Review'}
    Send-Key $w 13
    if(!$Burst){Wait-InkText $w ("Review"+[char]10)}
    [Desktop]::Unicode($app.Id,$w,'已确认')
    Save-Client $w "$stage-view"|Out-Null
    $value=Read-InkText $w
    $lineBreak=$value.IndexOf([char]10)
    $correct=$value -ceq ("Review"+[char]10+"已确认")
    Write-Record 'lines.jsonl' @{stage=$stage;length=$value.Length;lineBreak=$lineBreak;exact=$correct;burst=[bool]$Burst}
    if(!$correct){throw 'caption lost a line before submission'}
    Send-Key $w 13 17
    Wait-Absent $w @('anno-text-input')
    $script:stage="$Scale-caption-reopen"
    Click-InkPoint $w 169 160
    [void](Wait-Controls $w @('anno-text-input'))
    Send-Key $w 65 17
    [Desktop]::Unicode($app.Id,$w,'Discard')
    Send-Key $w 27
    Wait-Absent $w @('anno-text-input')
    Click-InkPoint $w 169 160
    [void](Wait-Controls $w @('anno-text-input'))
    Click-InkPoint $w 38 50
    Wait-Absent $w @('anno-text-input')
    $script:stage="$Scale-caption-size"
    foreach ($size in 0,1,2,3,4,2){ Set-NumberOption $w captionsize $size }
    $script:stage="$Scale-caption-color"
    Set-InkTint $w captioncolor 'D9472B'
    Find-InkProperty $w captioncolor
    Invoke-Control $w 'anno-prop-captioncolor'
    Invoke-Control $w 'anno-inherit'
    Wait-Absent $w @('anno-value')
    Set-InkTint $w captioncolor 'D9472B'
    foreach ($switch in 'outline','guide'){
        Find-InkProperty $w $switch
        $id="anno-prop-$switch"
        if(!(Wait-Controls $w @($id))[$id].selected){Invoke-Control $w $id}
        [void](Wait-Controls $w @($id) @($id))
    }
    Find-InkProperty $w outlinewidth
    Set-InkNumber $w outlinewidth 2
    Set-InkTint $w outlinecolor 'FFFFFF'
    $script:stage="$Scale-caption-move"
    Draw-Ink $p 169 160 130 -35
    Invoke-InkHistoryStep $w undo
    Invoke-InkHistoryStep $w redo
    Save-Client $w "$stage-view"|Out-Null
    $image=Complete-Ink $p -Original
    try {
        $pixels=Get-InkPixels $image
        $old=$pixels.CountRegion('256FE3',5,68,130,66,70)
        $new=$pixels.CountRegion('256FE3',5,198,96,70,70)
        $red=$pixels.CountRegion('D9472B',5,260,52,248,150)
        $white=$pixels.CountRegion('FFFFFF',5,260,52,248,150)
        $rows=for($row=52;$row -lt 202;$row++){
            if($pixels.CountRegion('D9472B',5,260,$row,248,1) -gt 0){$row}
        }
        $span=if($rows){$rows[-1]-$rows[0]}else{0}
        Write-Record 'badges.jsonl' @{stage=$stage; old=$old; badge=$new; fill=$red; outline=$white; span=$span}
        if($span -lt 32*$Scale/96){throw 'caption lost a line'}
        if ($old -ne 0 -or $new -lt 300 -or $red -lt 55 -or $white -lt 48){throw 'caption fill, outline or move failed'}
    }finally{$image.Dispose()}
}

function Test-InkHeld([int]$Scale){
    foreach($output in 'enter','copy','save','quick','pin','finish'){
        if($During -ne 'All' -and $output -ne $During){continue}
        $script:stage="$Scale-drawing-$output"
        $p=New-InkSheet $Scale
        $card=$desktopSource.Current
        $w=$p.main
        Invoke-Control $w 'anno-pencil'
        [void](Wait-Controls $w @('anno-prop-width') @('anno-pencil'))
        Set-InkSwatch $w '256FE3'
        Set-InkNumber $w width 10
        if($output -eq 'quick'){
            Assert-OcrPath $exports $directory -Directory
            $before=@(Get-ChildItem -LiteralPath $exports -File|ForEach-Object Name)
        }
        Draw-Ink $p 68 65 444 0
        [Desktop]::DragWithCheck($app.Id,$w,($card.X+148),($card.Y+477),444,0,{
            [Threading.Thread]::Sleep(125)
            [Desktop]::OutputDuringStroke($app.Id,$w,$output)
            # Distinguish the request-time state from a later button release.
            [Threading.Thread]::Sleep(240)
        })
        $file='capture-copy.png'
        if($output -eq 'finish'){
            Invoke-InkHistoryStep $w undo
            Invoke-InkHistoryStep $w undo
            if((Wait-Controls $w @('anno-undo'))['anno-undo'].enabled){throw 'right click committed twice'}
            Invoke-InkHistoryStep $w redo
            Invoke-InkHistoryStep $w redo
            Invoke-Control $w 'anno-copy'
        }elseif($output -eq 'save'){
            $title=if ($Language -eq 'zh') {'Lexift Next · 保存图片'} else {'Lexift Next · Save image'}
            $preview=Wait-Window $title
            [void](Wait-Controls $preview @('picture-save-submit','picture-save-png'))
            Save-Client $preview "$stage-preview"|Out-Null
            Invoke-Control $preview 'picture-save-submit'
            Wait-Window $title -Closed
            $file='output.png'
        }
        Wait-RegionClosed $p
        if($output -eq 'quick'){
            Assert-OcrPath $exports $directory -Directory
            $saved=@(Get-ChildItem -LiteralPath $exports -File|Where-Object Name -notin $before)
            if($saved.Count -ne 1 -or $saved[0].Name -cnotmatch '^Frame[-_ .0-9]+\.png$'){throw 'quick save publication failed'}
            $file='exports/'+$saved[0].Name
        }
        if($output -eq 'pin'){
            $title=if ($Language -eq 'zh'){'Lexift Next · 图片贴图'}else{'Lexift Next · Image pin'}
            $pin=[Desktop]::Find($app.Id,$title)
            if($pin -eq [IntPtr]::Zero -or $pin -eq [Desktop]::GetForegroundWindow()){throw 'missing pin or focus stolen'}
            $size=[Desktop]::Client($app.Id,$pin)
            if($size.Width -ne 605 -or $size.Height -ne 335){throw 'pin size changed'}
            Save-Client $pin "$stage-pin"|Out-Null
            [Desktop]::Close($app.Id,$pin)
            Wait-Window $title -Closed
        }
        $image=Read-Frame $file 605 335
        try{
            $pixels=Get-InkPixels $image
            $first=$pixels.CountRegion('256FE3',1,75,64,430,3)
            $second=$pixels.CountRegion('256FE3',1,75,236,430,3)
            Write-Record 'held.jsonl' @{stage=$stage;confirmed=$first;held=$second}
            $expected=if($output -in 'finish','pin'){1290}else{0}
            if($first -ne 1290 -or $second -ne $expected){throw 'wrong draft inclusion at output'}
        }finally{$image.Dispose()}
        if($output -eq 'save'){
            $path=Join-Path $directory 'output.png'
            Assert-OcrPath $path $directory
            Move-Item -LiteralPath $path -Destination (Join-Path $directory "drawing-$Scale.png")
        }
    }
}

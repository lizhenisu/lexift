using namespace Lexift.Appearance
using namespace System.Drawing

function Get-SelectionExtent([IntPtr]$Window) {
    $rows=Wait-Controls $Window @('capture-size','anno-copy','capture-add','capture-remove')
    $text=$rows['capture-size'].name
    if ($text -notmatch '^(\d+) × (\d+)$'){throw 'mask dimensions missing'}
    Write-Record 'extents.jsonl' @{stage=$stage; width=[int]$Matches[1];height=[int]$Matches[2]}
    return @([int]$Matches[1],[int]$Matches[2])
}

function Trace-Box([IntPtr]$Window,[int]$Left,[int]$Top,[int]$Width,[int]$Height) {
    $c=$desktopSource.Current
    $x=$c.X+$Left
    $y=$c.Y+$Top
    $right=$x+$Width
    $bottom=$y+$Height
    [Desktop]::DragWithCheck($app.Id,$Window,$x,$y,$Width,0,[Action]{
        $sx=$right
        $sy=$y
        foreach($where in @(@($right,$bottom),@($x,$bottom),@($x,$y))){
            for($i=1;$i -le 10;$i++){
                if(![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window){throw 'gesture lost capture'}
                [Desktop]::Move(($sx + ($where[0]-$sx)*$i/10),($sy + ($where[1]-$sy)*$i/10))
                [Threading.Thread]::Sleep(35)
            }
            $sx=$where[0]
            $sy=$where[1]
        }
    })
}

function Test-Masks([int]$Scale) {
    $script:stage="$Scale-mask-outline"
    $pair=Open-Screen $Scale
    $w=$pair.main
    $c=$desktopSource.Current
    Invoke-Control $w 'capture-freehand'
    [Threading.Thread]::Sleep(130)
    Trace-Box $w 240 236 290 205
    Save-Client $w "$stage-tools"|Out-Null
    $original=Get-SelectionExtent $w
    if ([Math]::Abs($original[0]-290) -gt 12 -or [Math]::Abs($original[1]-205) -gt 12){throw 'unexpected hand-drawn bounds'}
    $script:stage="$Scale-mask-subtract"
    Invoke-Control $w 'capture-remove'
    [Threading.Thread]::Sleep(115)
    $state=Read-Controls $w
    if($state.ContainsKey('anno-copy')){throw 'subtract not armed'}
    Trace-Box $w 300 280 90 98
    Save-Client $w "$stage-tools"|Out-Null
    $hole=Get-SelectionExtent $w
    if($hole[0] -ne $original[0] -or $hole[1] -ne $original[1]){throw 'hole changed outer bounds'}
    $script:stage="$Scale-mask-add"
    Invoke-Control $w 'capture-add'
    [Threading.Thread]::Sleep(115)
    if((Read-Controls $w).ContainsKey('anno-copy')){throw 'addition not armed'}
    Trace-Box $w 572 271 82 104
    $all=Get-SelectionExtent $w
    if ($all[0] -lt 400 -or $all[0] -gt 424 -or $all[1] -ne $original[1]){throw 'additional area missing'}
    Save-Client $w "$stage-tools"|Out-Null
    $script:stage="$Scale-mask-move"
    [Desktop]::Drag($app.Id,$w,($c.X+282),($c.Y+330),21,19)
    Send-Key $w 39
    $moved=Get-SelectionExtent $w
    if ($all[0] -ne $moved[0] -or $all[1] -ne $moved[1]){throw 'moving changed coverage size'}
    Send-Key $w 13
    Wait-RegionClosed $pair
    $bitmap=Read-Frame 'capture-copy.png' $moved[0] $moved[1]
    try{
        $color=[ColorTranslator]::FromHtml($c.Color).ToArgb()
        $transparent=0
        $visible=0
        $mixed=0
        for ($y=0;$y -lt $bitmap.Height;$y++){
            for ($x=0;$x -lt $bitmap.Width;$x++){
                $pixel=$bitmap.GetPixel($x,$y)
                if($pixel.A -eq 0){$transparent++}
                elseif($pixel.A -lt 255){$mixed++}
                elseif($pixel.ToArgb() -eq $color){$visible++}
                else{throw 'wrong source color inside mask'}
            }
        }
        if ($bitmap.GetPixel(100,90).A -ne 0 -or $bitmap.GetPixel(315,91).A -ne 0 -or
            $bitmap.GetPixel(32,99).A -ne 255 -or $bitmap.GetPixel(360,78).A -ne 255 -or
            $visible -lt 50000 -or $visible -gt 61200 -or $transparent -lt 18000){throw 'hole or island pixel mismatch'}
        Write-Record 'outputs.jsonl' @{stage=$stage; alpha_edges=$mixed; clear=$transparent; matched=$visible}
    }finally{$bitmap.Dispose()}
}

function Test-Cursor([int]$Scale) {
    $script:stage="$Scale-cursor"
    $pair=Open-Screen $Scale
    $c=$desktopSource.Current
    Select-Block $pair 102 138 198 105
    Send-Key $pair.main 192
    [Threading.Thread]::Sleep(130)
    $rows=Read-Controls $pair.main
    if ($rows.ContainsKey('capture-feedback')){throw 'fixture lacks cursor'}
    Save-Client $pair.main "$stage-visible"|Out-Null
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 198 105
    try {
        $expected=[ColorTranslator]::FromHtml($c.Color).ToArgb()
        $changed=0
        for($y=0;$y -lt 105;++$y){
            for($x=0;$x -lt 198;++$x){
                if($image.GetPixel($x,$y).ToArgb() -ne $expected){
                    if($x -lt 22 -or $x -gt 117 -or $y -lt 8){throw 'pointer in wrong location'}
                    $changed++
                }
            }
        }
        if ($changed -lt 15 -or $changed -gt 2300){throw 'missing or excessive cursor coverage'}
        Write-Record 'outputs.jsonl' @{stage=$stage;changed=$changed;total=20790}
    }finally{$image.Dispose()}
    $script:stage="$Scale-cursor-disabled"
    $pair=Open-Screen $Scale
    Select-Block $pair 102 138 198 105
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 198 105
    try{Assert-Frame $image $c.Color}finally{$image.Dispose()}
}

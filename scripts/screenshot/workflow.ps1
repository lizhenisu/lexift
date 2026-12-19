using namespace Lexift.Appearance
using namespace System.Drawing

function Set-SourcePalette([ValidateSet(0,1)][int]$Index) {
    if ($desktopSource.Closed -or $desktopSource.Process.HasExited){throw 'fixture closed'}
    $desktopSource.Process.StandardInput.WriteLine("palette $Index")
    $answer=Read-OcrSourceReply $desktopSource.Process
    $cards=@($answer.Displays)
    if (!$answer.Ok -or $cards.Count -ne 2){throw 'card update failed'}
    foreach ($card in $cards) {
        $expected=if ($Index) {if ($card.Dpi -eq 120){'#57724F'}else{'#C27334'}}
            else {if ($card.Dpi -eq 120){'#584676'}else{'#24465B'}}
        if ($card.Color -cne $expected -or -not [Desktop]::Owned($desktopSource.Pid,[IntPtr]$card.Hwnd) -or
            $card.Hwnd -notin $desktopSource.Displays.Hwnd){throw 'incorrect card identity or palette'}
    }
    $desktopSource.Displays=$cards
    $desktopSource.Current=$cards|Where-Object Dpi -eq $desktopSource.Current.Dpi
    [void][Desktop]::DwmFlush()
}
function Wait-Switch($Pair,[string]$Size) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $tree=@{}
    do {
        [Threading.Thread]::Sleep(65)
        if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 4500){
            $seen=''
            if ($null -ne $tree -and $tree.ContainsKey('capture-size') -and $tree['capture-size'].name -match '^\d+ × \d+$'){$seen=$tree['capture-size'].name}
            Write-Record 'handoff.jsonl' @{stage=$stage;expected=$Size;observed=$seen;owned=[Desktop]::Owned($app.Id,$Pair.main);front=([Desktop]::GetForegroundWindow() -eq $Pair.main)}
            throw 'missing or invalid frame handoff'
        }
        if ([Desktop]::GetForegroundWindow() -ne $Pair.main){continue}
        if ([Desktop]::FindExcept($app.Id,$overlayTitle,$Pair.main) -ne $Pair.second){continue}
        $tree=Read-Controls $Pair.main
        if ($tree.ContainsKey('capture-feedback')){throw 'unexpected frozen-frame error'}
        if ($Size -and $tree.ContainsKey('anno-copy') -and $tree['capture-size'].name -ceq $Size){return}
        if (-not $Size -and $tree.ContainsKey('capture-rectangle') -and !$tree.ContainsKey('anno-save')){return}
    } while($true)
}
function Test-Frames([int]$Scale) {
    $script:stage="$Scale-refresh"
    $pair=Open-Screen $Scale
    $c=$desktopSource.Current
    $original=$c.Color
    Select-Block $pair 80 240 605 335
    Invoke-Control $pair.main 'anno-rectangle'
    [Threading.Thread]::Sleep(140)
    [Desktop]::Drag($app.Id,$pair.main,($c.X+160),($c.Y+315),245,126)
    if (!(Wait-Controls $pair.main @('anno-undo'))['anno-undo'].enabled){throw 'ink missing before refresh'}
    Set-SourcePalette 1
    if ([Desktop]::GetForegroundWindow() -ne $pair.main){throw 'source stole focus during update'}
    Send-Key $pair.main 116
    [Threading.Thread]::Sleep(220)
    Wait-Switch $pair '605 × 335'
    $after=Wait-Controls $pair.main @('anno-undo','anno-rectangle')
    if (!$after['anno-undo'].enabled){throw 'refresh lost annotations'}
    Save-Client $pair.main "$stage-after"|Out-Null
    Send-Key $pair.main 90 17
    [Threading.Thread]::Sleep(100)
    $after=Wait-Controls $pair.main @('anno-undo','anno-redo')
    if ($after['anno-undo'].enabled -or !$after['anno-redo'].enabled){throw 'refresh lost undo position'}
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 605 335
    $fresh=$desktopSource.Current.Color
    if ($fresh -ceq $original){throw 'fixture did not change'}
    try {Assert-Frame $image $fresh}finally{$image.Dispose()}

    $script:stage="$Scale-history-frame"
    Set-SourcePalette 0
    $pair=Open-Screen $Scale
    Send-Key $pair.main 188
    Wait-Switch $pair '605 × 335'
    Save-Client $pair.main "$stage-recalled"|Out-Null
    Send-Key $pair.main 116
    Wait-Controls $pair.main @('capture-feedback') | Out-Null
    Send-Key $pair.main 27
    Send-Key $pair.main 190
    Wait-Switch $pair ''
    Send-Key $pair.main 188
    Wait-Switch $pair '605 × 335'
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 605 335
    try {Assert-Frame $image $fresh}finally{$image.Dispose()}
    $script:stage="$Scale-geometry-only"
    $pair=Open-Screen $Scale
    Send-Key $pair.main 82
    Wait-Switch $pair '605 × 335'
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 605 335
    try {Assert-Frame $image $original}finally{$image.Dispose()}
}

function Test-Pin([int]$Scale) {
    $script:stage="$Scale-pin"
    $title=if ($Language -eq 'zh'){'Lexift Next · 图片贴图'}else{'Lexift Next · Image pin'}
    $pair=Open-Screen $Scale
    Select-Block $pair 356 175 340 163
    Invoke-Control $pair.main 'anno-pin'
    Wait-RegionClosed $pair
    $pin=[Desktop]::Find($app.Id,$title)
    if ($pin -eq [IntPtr]::Zero){throw 'pin not visible'}
    $size=[Desktop]::Client($app.Id,$pin)
    if ($size.Width -ne 340 -or $size.Height -ne 163){throw 'wrong physical pin size'}
    Save-Client $pin "$stage-actual"|Out-Null
    $image=Read-Frame 'capture-copy.png' 340 163
    try {Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
    # The next capture temporarily suspends pins, and dismissal restores them.
    $script:stage="$Scale-pin-restore"
    $pair=Open-Screen $Scale
    if ([Desktop]::Find($app.Id,$title) -ne [IntPtr]::Zero){throw 'stale pin in capture'}
    Send-Key $pair.main 27
    Wait-RegionClosed $pair
    if ([Desktop]::Find($app.Id,$title) -ne $pin){throw 'pin not restored'}
    [Desktop]::Close($app.Id,$pin)
    Wait-Window $title -Closed
    $script:stage="$Scale-pin-small"
    $pair=Open-Screen $Scale
    Select-Block $pair 315 215 96 23
    Send-Key $pair.main 84 17
    Wait-Controls $pair.main @('capture-reset','capture-keep') | Out-Null
    Save-Client $pair.main "$stage-prompt"|Out-Null
    Send-Key $pair.main 27
    Wait-Controls $pair.main @('anno-pin','capture-size') | Out-Null
    if ([Desktop]::Find($app.Id,$title) -ne [IntPtr]::Zero){throw 'pin created after declining'}
    Send-Key $pair.main 84 17
    Wait-Controls $pair.main @('capture-reset','capture-keep') | Out-Null
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $pin=[Desktop]::Find($app.Id,$title)
    if ($pin -eq [IntPtr]::Zero){throw 'small pin not created'}
    $image=Read-Frame 'capture-copy.png' 96 23
    try {Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
    [Desktop]::Close($app.Id,$pin)
    Wait-Window $title -Closed
}

function Test-Quick([int]$Scale) {
    $script:stage="$Scale-save-close"
    $pair=Open-Screen $Scale
    Select-Block $pair 252 276 308 153
    Send-Key $pair.main 83 17
    $title=if ($Language -eq 'zh') {'Lexift Next · 保存图片'} else {'Lexift Next · Save image'}
    $dialog=Wait-Window $title
    Wait-Controls $dialog @('picture-save-submit')|Out-Null
    Send-Key $dialog 27
    Wait-Window $title -Closed
    Wait-RegionClosed $pair
    $script:stage="$Scale-quick"
    Assert-OcrPath $exports $directory -Directory
    $before=@(Get-ChildItem -LiteralPath $exports -File | ForEach-Object Name)
    $pair=Open-Screen $Scale
    Select-Block $pair 339 211 368 165
    [Desktop]::QuickSave($app.Id,$pair.main)
    Wait-RegionClosed $pair
    $saved=@(Get-ChildItem -LiteralPath $exports -File|Where-Object Name -notin $before)
    if ($saved.Count -ne 1 -or $saved[0].Name -cnotmatch '^Frame[-_ .0-9]+\.png$'){throw 'quick save publication failed'}
    $image=Read-Frame ("exports/"+$saved[0].Name) 368 165
    try {Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
}

function Test-Keys([int]$Scale) {
    $script:stage="$Scale-keyboard"
    $pair=Open-Screen $Scale
    $c=$desktopSource.Current
    [Desktop]::Move(($c.X+288),($c.Y+304))
    [Threading.Thread]::Sleep(85)
    Send-Key $pair.main 68
    Send-Key $pair.main 87
    $p=[Desktop]::Cursor()
    if($p.X -ne ($c.X+289) -or $p.Y -ne ($c.Y+303)){throw 'WASD mismatch'}
    Send-Key $pair.main 67 18
    Wait-RegionClosed $pair
    $digest=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes("$($p.X), $($p.Y)")))
    if ([IO.File]::ReadAllText((Join-Path $directory 'capture-text.sha256')) -ine $digest){throw 'position mismatch'}
    $pair=Open-Screen $Scale
    Select-Block $pair 216 155 222 175
    Send-Key $pair.main 39 17
    Wait-Switch $pair '223 × 175'
    $script:stage="$Scale-contract"
    Send-Key $pair.main 38 16
    Wait-Switch $pair '223 × 174'
    Send-Key $pair.main 39
    Send-Key $pair.main 67 17
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 223 174
    try {Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
}
function Test-Cycles([int]$Scale,[int]$Cycles){
    Save-RecognitionUsage "$Scale-before"
    for($i=1;$i -le $Cycles;$i++){
        $script:stage="$Scale-open-$i"
        $pair=Open-Screen $Scale
        Send-Key $pair.main 27
        Wait-RegionClosed $pair
        if ($i -in 1,5,$Cycles -or $i%10 -eq 0){
            [Threading.Thread]::Sleep(160)
            Save-RecognitionUsage "$Scale-$i"
        }
    }
}

function Test-HoldRefresh([int]$Scale){
    $script:stage="$Scale-refresh-hold"
    $pair=Open-Screen $Scale
    $card=$desktopSource.Current
    Select-Block $pair 80 240 605 335
    $w=$pair.main
    $row=(Wait-Controls $w @('style-refresh'))['style-refresh']
    $client=[Desktop]::Client($app.Id,$w)
    $x=$client.Left+$row.x+[int]($row.width/2)
    $y=$client.Top+$row.y+[int]($row.height/2)
    # Keep the primary button down over the same real control. The source
    # switches after the initial sample and switches back after release.
    [Desktop]::DragWithCheck($app.Id,$w,$x,$y,0,0,[Action]{
        [Threading.Thread]::Sleep(360)
        Set-SourcePalette 1
        if([Desktop]::GetForegroundWindow() -ne $w -or ![Desktop]::Owned($app.Id,$pair.second)) {throw 'refresh hid a retained client'}
        [Threading.Thread]::Sleep(1200)
        if([Desktop]::GetForegroundWindow() -ne $w -or ![Desktop]::Owned($app.Id,$pair.second)) {throw 'lost refresh focus'}
    })
    $fresh=if($Scale -eq 120){'#57724F'}else{'#C27334'}
    Set-SourcePalette 0
    [Threading.Thread]::Sleep(420)
    Wait-Switch $pair '605 × 335'
    Save-Client $w "$stage-ready"|Out-Null
    Send-Key $w 13
    Wait-RegionClosed $pair
    $bitmap=Read-Frame 'capture-copy.png' 605 335
    try{Assert-Frame $bitmap $fresh}finally{$bitmap.Dispose()}
    $script:stage="$Scale-refresh-once"
    $pair=Open-Screen $Scale
    Select-Block $pair 80 240 605 335
    Set-SourcePalette 1
    Invoke-Control $pair.main 'style-refresh'
    [Threading.Thread]::Sleep(520)
    Wait-Switch $pair '605 × 335'
    Set-SourcePalette 0
    [Threading.Thread]::Sleep(470)
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $bitmap=Read-Frame 'capture-copy.png' 605 335
    try{Assert-Frame $bitmap $fresh}finally{$bitmap.Dispose()}
}

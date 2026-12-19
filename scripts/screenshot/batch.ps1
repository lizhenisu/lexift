using namespace Lexift.Appearance
using namespace System.Drawing

function Set-BatchChoice([ValidateSet('first','second','cancel')][string]$Choice) {
    Assert-OcrProfile
    $path=Join-Path $directory 'save-picker'
    Assert-OcrPath $path $directory
    if (!$batchPicker -or [Lexift.Installation.Native]::Inspect($path,$false) -cne $batchPicker) {throw 'directory choice marker changed'}
    [IO.File]::WriteAllText($path,$Choice)
}

function Test-Batch([int]$Scale){
    Assert-OcrProfile
    $retry=Join-Path $directory 'exports 2'
    if($Scale -eq 120){
        New-Item -ItemType Directory -Path $retry|Out-Null
        $file=Join-Path $directory 'save-picker'
        [IO.File]::Open($file,'CreateNew','Write','None').Dispose()
        $script:batchPicker=[Lexift.Installation.Native]::Inspect($file,$false)
    }
    Assert-OcrPath $exports $directory -Directory
    Assert-OcrPath $retry $directory -Directory
    $before=@(Get-ChildItem -LiteralPath $exports -File|ForEach-Object Name)
    $old=@(Get-ChildItem -LiteralPath $retry -File|ForEach-Object Name)
    $script:stage="$Scale-batch-previous"
    $pair=Open-Screen $Scale
    Select-Block $pair 287 173 273 142
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $script:stage="$Scale-batch-select"
    $pair=Open-Screen $Scale
    $c=$desktopSource.Current
    Invoke-Control $pair.main 'capture-multiple'
    [void](Wait-Controls $pair.main @('capture-area-count','capture-area-close'))
    [Desktop]::Drag($app.Id,$pair.main,($c.X+242),($c.Y+210),183,114)
    [void](Wait-Controls $pair.main @('capture-area-1','capture-area-remove'))
    [Desktop]::Drag($app.Id,$pair.main,($c.X+538),($c.Y+341),-178,-101)
    [void](Wait-Controls $pair.main @('capture-area-2'))
    [Desktop]::Click($app.Id,$pair.main,($c.X+394),($c.Y+275))
    Send-Key $pair.main 46
    [Threading.Thread]::Sleep(120)
    $one=Wait-Controls $pair.main @('capture-area-1')
    if ($one.ContainsKey('capture-area-2') -or $one['capture-area-1'].name -notmatch '184 × 115'){throw 'incorrect overlap priority'}
    [Desktop]::Drag($app.Id,$pair.main,($c.X+312),($c.Y+261),21,30)
    [Threading.Thread]::Sleep(95)
    $monitors=@($desktopSource.Displays|Sort-Object X)
    $left,$right=$monitors
    $x=$right.X
    $top=[Math]::Max([int]$left.Y,[int]$right.Y)+320
    if($c.X -eq $left.X){
        [Desktop]::Drag($app.Id,$pair.main,($x-180),$top,379,109)
    }else{
        [Desktop]::Drag($app.Id,$pair.main,($x+199),($top+109),-379,-109)
    }
    $w=$pair.second
    [void](Wait-Controls $w @('capture-area-export','capture-size'))
    if([Desktop]::GetForegroundWindow() -ne $w){throw 'handoff failed'}
    Save-Client $pair.main "$stage-first"|Out-Null
    Save-Client $pair.second "$stage-second"|Out-Null
    Set-SourcePalette 1
    $script:stage="$Scale-batch-cancel"
    Set-BatchChoice cancel
    Invoke-Control $w 'capture-area-export'
    [Threading.Thread]::Sleep(255)
    [void](Wait-Controls $w @('capture-area-export','capture-size'))
    if(@(Get-ChildItem -LiteralPath $exports -File|Where-Object Name -notin $before).Count){throw 'cancel saved a file'}
    $script:stage="$Scale-batch-first"
    Set-BatchChoice first
    $fixture=if ($Scale -eq 120){'batch-fail-2'}else{'batch-pause-2'}
    $marker=Join-Path $directory $fixture
    [IO.File]::Open($marker,'CreateNew','Write','None').Dispose()
    $faultIdentity=[Lexift.Installation.Native]::Inspect($marker,$false)
    Send-Key $w 13
    if($Scale -eq 96){
        $clock=[Diagnostics.Stopwatch]::StartNew()
        do{
            [Threading.Thread]::Sleep(35)
            $rows=Read-Controls $w
            if($clock.ElapsedMilliseconds -gt 3000){throw 'progress missing'}
        }until ($rows.ContainsKey('capture-area-stop') -and $rows['capture-area-count'].name -match '^1 / 2 ')
        Invoke-Control $w 'capture-area-stop'
    }
    $rows=Wait-Controls $w @('capture-area-export','capture-area-count')
    if($rows['capture-area-count'].name -notmatch '^1 / 2 '){throw 'partial progress not retained'}
    Save-Client $w "$stage-partial"|Out-Null
    if(!$faultIdentity -or [Lexift.Installation.Native]::Inspect($marker,$false) -cne $faultIdentity){throw 'fault fixture changed'}
    Assert-OcrPath $marker $directory
    Move-Item -LiteralPath $marker -Destination (Join-Path $directory "$fixture-retired")
    $kept=@(Get-ChildItem -LiteralPath $exports -File|Where-Object Name -notin $before)
    if($kept.Count -ne 1 -or $kept[0].Name -notmatch '-1\.png$'){throw 'partial output mismatch'}
    $image=Read-Frame ("exports/"+$kept[0].Name) 184 115
    try{Assert-Frame $image $c.Color}finally{$image.Dispose()}
    Set-BatchChoice second
    $script:stage="$Scale-batch-retry"
    Send-Key $w 13
    Wait-RegionClosed $pair
    $new=@(Get-ChildItem -LiteralPath $retry -File|Where-Object Name -notin $old)
    if($new.Count -ne 1 -or $new[0].Name -notmatch '-2\.png$'){throw 'retry duplicated or renumbered work'}
    $image=Read-Frame ('exports 2/'+$new[0].Name) 380 110
    try{
        $a=[ColorTranslator]::FromHtml($left.Color).ToArgb()
        $b=[ColorTranslator]::FromHtml($right.Color).ToArgb()
        for($row=0;$row -lt 110;++$row){
            for($col=0;$col -lt 380;++$col){
                $expected=if($col -lt 180){$a}else{$b}
                if($image.GetPixel($col,$row).ToArgb() -ne $expected){throw 'wrong frozen content'}
            }
        }
        Write-Record 'outputs.jsonl' @{stage=$stage; exact=41800; left=180;right=200;retry_count=$new.Count}
    }finally{$image.Dispose()}
    Set-SourcePalette 0
    $script:stage="$Scale-batch-history"
    $pair=Open-Screen $Scale
    Send-Key $pair.main 82
    Wait-Switch $pair '273 × 142'
    Send-Key $pair.main 87 17
    Wait-RegionClosed $pair
}

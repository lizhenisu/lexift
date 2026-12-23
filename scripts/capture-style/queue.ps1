using namespace Lexift.Appearance
using namespace Lexift.Installation

function Wait-StyleExports([int]$Count,[int]$Timeout=4000){
    $path=Join-Path $directory 'exports'
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-OcrProfile
        if ($app.HasExited -or [Lexift.Installation.Native]::Inspect($path,$true) -cne $places['exports']){
            throw 'lost synthetic output folder'
        }
        $ready=@([IO.Directory]::EnumerateFiles($path,'*.png')|Where-Object {
            [IO.Path]::GetFileName($_) -cmatch '^文档 2\.0-\d{8}-\d{6}-\d{3}(?:-\d+)?\.png$'
        }).Count
        if ($ready -gt $Count){throw 'unexpected automatic output'}
        if ($ready -eq $Count){return}
        [Threading.Thread]::Sleep(20)
    } while ($watch.ElapsedMilliseconds -lt $Timeout)
    throw 'automatic output did not finish'
}

function Initialize-DelayedWriter {
    Assert-OcrProfile
    New-StyleFolder 'exports'
    $script:marker=Join-Path $directory 'auto-delay'
    $file=[IO.File]::Open($marker,'CreateNew','Write','None')
    try {
        $file.Write([Text.Encoding]::ASCII.GetBytes('hold'))
        $script:markerId=[Lexift.Installation.Native]::FileIdentity($file.SafeFileHandle)
    }finally{$file.Dispose()}
}

function Test-StyleQueue {
    Initialize-DelayedWriter
    $path=Join-Path $directory 'exports'
    $copies=@{}
    $timer=[Diagnostics.Stopwatch]::StartNew()
    foreach ($i in 1..3){
        $script:stage="$scale-queue-$i"
        $script:pair=Open-Screen $scale
        $script:hw=$pair.main
        $width=280+$i*16
        $height=144+$i*8
        Select-Block $pair 335 232 $width $height
        if ($i -eq 1){$timer.Restart()}
        Send-Key $hw 67 17
        Wait-RegionClosed $pair
        $elapsed=$timer.ElapsedMilliseconds
        if ($elapsed -ge 3500){throw 'could not exercise busy worker within its delay'}
        $hash=[Lexift.Installation.Native]::Hash((Join-Path $directory 'capture-copy.png'))
        if ($copies.ContainsKey($hash)){throw 'copy output did not change'}
        $copies[$hash]=@{index=$i;width=$width;height=$height}
        Write-Record 'quick.jsonl' @{test=$stage;ms=$elapsed;sha=$hash}
    }
    Assert-StyleFiles
    Assert-StyleWarning 'queue'
    $script:stage="$scale-queue-latest"
    $image=Read-Frame 'capture-copy.png' $width $height
    try{Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
    Wait-StyleExports 2 9000
    Assert-OcrProfile
    if ([Lexift.Installation.Native]::Inspect($marker,$false) -cne $markerId){throw 'marker changed'}
    foreach ($file in [IO.Directory]::GetFileSystemEntries($path)){
        $hash=[Lexift.Installation.Native]::Hash($file)
        if (!$copies.ContainsKey($hash) -or $copies[$hash].index -eq 3){throw 'wrong pixels saved'}
        $sample=$copies[$hash]
        $copies.Remove($hash)
        $script:stage="$scale-queue-output-$($sample.index)"
        $image=Read-Frame ([IO.Path]::GetRelativePath($directory,$file)) $sample.width $sample.height
        try{Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
        $published[$file]=$hash
    }
    if ($copies.Count -ne 1){throw 'lost a queued image'}
    Assert-StyleFiles
    Write-Record 'quick.jsonl' @{test='queue';admitted=2;declined=1;latest_copy=$true;staging=0}
}

function Test-StyleShutdown {
    Initialize-DelayedWriter
    $scenario=$Case
    Open-Style
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Send-Key $hw 67 17
    Wait-RegionClosed $pair
    $script:stage="$scale-$scenario-exit"
    $copy=[Lexift.Installation.Native]::Hash((Join-Path $directory 'capture-copy.png'))
    $color=$desktopSource.Current.Color
    Stop-OcrSource $desktopSource
    $script:desktopSource=$null
    Set-TestFocus
    $panel=Open-HotPanel 32
    if ($Case -eq 'drain' -and $timer.ElapsedMilliseconds -lt 1900){
        [Threading.Thread]::Sleep([int](1900-$timer.ElapsedMilliseconds))
    }
    Assert-StyleFiles
    Invoke-PanelCommand $panel 'quit' 'app.quit'
    $start=$timer.ElapsedMilliseconds
    if ($Case -eq 'quit'){
        if ($start -ge 1450){throw 'quit was too late to exercise the shutdown deadline'}
        $text=if($Language -eq 'zh'){'自动保存超时，请检查保存目录。'}else{'Auto-save timed out. Check the save folder.'}
        do {
            if ($app.HasExited -or $timer.ElapsedMilliseconds-$start -gt 3400){throw 'missing timeout warning'}
            $tip=[Lexift.Appearance.Desktop]::FindExcept($app.Id,'Lexift Next',$panel)
            if ($tip -ne [IntPtr]::Zero -and $tip -ne $panel){break}
            [Threading.Thread]::Sleep(25)
        }while($true)
        $tree=Wait-Controls $tip @('tip-status')
        if ($tree['tip-status'].name -cne $text -or
            [Lexift.Appearance.Desktop]::GetForegroundWindow() -eq $tip){throw 'incorrect timeout notice'}
        Save-Client $tip $stage|Out-Null
    }
    Confirm-Exit
    $duration=$timer.ElapsedMilliseconds-$start
    if ($duration -gt 4950){throw 'unbounded shutdown'}
    foreach($key in 32,49,65,83,84,88){Wait-KeyState $key $true}
    Assert-OcrProfile
    if ([Lexift.Installation.Native]::Inspect($marker,$false) -cne $markerId){throw 'changed marker'}
    if ($Case -eq 'drain'){
        Assert-StyleFiles 'exports' -ExpectedColor $color
        if ($published.Count -ne 1 -or $copy -cnotin $published.Values){throw 'exit did not flush the accepted image'}
    }else{Assert-StyleFiles}
    if ([Lexift.Installation.Native]::Hash((Join-Path $directory 'capture-copy.png')) -cne $copy){throw 'copy lost at exit'}
    Write-Record 'quick.jsonl' @{test=$stage;quit_after_ms=$start;exit_ms=$duration;saved=$published.Count;staging=0}
}

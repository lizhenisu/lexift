using namespace Lexift.Appearance

function Read-HistoryUsage([int]$Round,[string]$Phase){
    Assert-HistoryRoot
    if ($app.HasExited){throw 'unexpected host termination'}
    $app.Refresh()
    $owned=[Lexift.Lifecycle.Desktop]::Count($app.Id)
    $gpu=$query.Read($app.Id)
    $capture=@{
        test=$tag;round=$Round;phase=$Phase;elapsed_ms=$sinceStart.ElapsedMilliseconds
        handles=$app.HandleCount;threads=$app.Threads.Count
        private_bytes=$app.PrivateMemorySize64;working_set=$app.WorkingSet64
        gdi=[Lexift.Lifecycle.Desktop]::Objects($app,0)
        user=[Lexift.Lifecycle.Desktop]::Objects($app,1)
        windows=$owned.Total;visible=$owned.Visible;gpu_instances=$gpu.MemoryInstances
        gpu_commit=$gpu.CommittedBytes;gpu_local=$gpu.DedicatedBytes;gpu_shared=$gpu.SharedBytes
    }
    Write-Record 'samples.jsonl' $capture
    if ($Phase -eq 'closed' -and $owned.Visible -ne 0){throw 'host retained a visible window'}
    return $capture
}

function Wait-HistoryWindowRelease([IntPtr]$Hwnd){
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::Alive($app.Id,$Hwnd)){
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 1600){throw 'owned HWND was only hidden'}
        [Threading.Thread]::Sleep(20)
    }
}

function Test-HistorySuspension {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    foreach ($marker in 'headless','pages'){
        $script:stage="$tag/wait-$marker"
        $path=Join-Path $directory $marker
        do {
            if ($timer.ElapsedMilliseconds -gt 76000 -or $app.HasExited){throw 'suspension signal missing'}
            [Threading.Thread]::Sleep(200)
            Assert-HistoryRoot
        }until([Lexift.Installation.Native]::Inspect($path,$false))
        if ([IO.File]::ReadAllText($path) -cne [string]$app.Id){throw 'wrong idle signal'}
        $process=Read-HistoryUsage $Cycles $marker
        if ($process.visible -ne 0){throw 'unexpected visible window after suspension'}
        Write-Record 'checks.jsonl' @{test=$stage;after_settle_ms=$timer.ElapsedMilliseconds;gpu=$process.gpu_commit}
    }
    $script:stage="$tag/restore-after-suspend"
    Set-TestFocus
    [Desktop]::Move(($display.Work.Left+220),($display.Work.Top+160))
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $script:window=Wait-Window $title
    [void](Wait-HistoryTree @('images-row-1','images-row-2','images-row-3') -Enabled @('images-edit','images-save'))
    Save-HistoryView 'after-suspend'
    [void](Read-HistoryUsage $Cycles 'resumed')
    Send-Key $window 27
    Wait-Window $title -Closed
    Wait-HistoryWindowRelease $window
}

function Test-HistoryCycles {
    $peer=$displays|Where-Object Dpi -ne $requestedDpi|Select-Object -First 1
    if ($null -eq $peer){throw 'two different DPI settings required'}
    $saveTitle=if ($locale -eq 'zh'){'Lexift Next · 保存图片'}else{'Lexift Next · Save image'}
    $sizes=@('360 × 320 px','250 × 730 px','480 × 286 px')
    $sinceStart=[Diagnostics.Stopwatch]::StartNew()
    $query=[Lexift.Lifecycle.GpuCounters]::new()
    $gpuSamples=0
    $warm=$null
    try {
        Start-HistoryWindow 'images'
        if ($MeasureSuspend -and ([IO.Path]::Exists((Join-Path $directory 'headless')) -or
            [IO.Path]::Exists((Join-Path $directory 'pages')))){throw 'stale suspension evidence'}
        for($i=1;$i -le $Cycles;++$i){
            $screen=if($i%2 -eq 1){$display}else{$peer}
            $script:stage="$tag/cycle-$i-open"
            if ($i -gt 1){
                Set-TestFocus
                [Desktop]::Move(($screen.Work.Left+224),($screen.Work.Top+175))
                $panel=Open-HotPanel
                Invoke-PanelCommand $panel 'tpls' 'history.images'
                $script:window=Wait-Window $title
            }
            Assert-HistoryRoot
            [Desktop]::Place($app.Id,$window,$screen,720,498)
            if ([Desktop]::GetDpiForWindow($window) -ne $screen.Dpi){throw 'history display not applied'}
            $id=1+(($i-1)%3)
            $row="images-row-$id"
            $rows=@('images-row-1','images-row-2','images-row-3')
            $tree=Wait-HistoryTree $rows -Enabled @('images-save')
            if (!$tree[$row].selected){Click-History $row}
            $tree=Wait-HistoryTree $rows -Enabled @('images-save')
            if (!$tree[$row].selected){throw 'wrong history row before preview'}
            Click-History 'images-save'
            $script:stage="$tag/cycle-$i-verify"
            $preview=Wait-Window $saveTitle
            $state=Wait-Controls $preview @('picture-save-name','picture-save-submit','picture-save-dimensions')
            if ($state['picture-save-dimensions'].name -cne $sizes[$id-1] -or
                !$state['picture-save-name'].focused -or [Desktop]::GetDpiForWindow($preview) -ne $screen.Dpi){
                throw 'preview sourced a retired image, focus or monitor'
            }
            $sample=($i -le 2 -or $i -eq $Cycles -or $i%10 -eq 0)
            if ($sample){
                $opened=Read-HistoryUsage $i 'preview'
                if ($opened.gpu_instances -gt 0 -and $opened.gpu_commit -gt 0){++$gpuSamples}
            }
            if ($i -le 2 -or $i -eq $Cycles){
                $image=Save-Client $preview "$tag-cycle-$i"
                if ($image.Count('6545BB',5) -lt 800 -or $image.Count('E1D5FF',5) -lt 800){
                    throw 'preview pixels missing'
                }
            }
            $script:stage="$tag/cycle-$i-retire"
            Send-Key $preview 27
            Wait-Window $saveTitle -Closed
            Wait-HistoryWindowRelease $preview
            if ((Wait-Window $title) -ne $window){throw 'preview cancellation replaced history'}
            $state=Wait-HistoryTree $rows -Enabled @('images-save')
            if (!$state[$row].selected){throw 'preview cancellation changed selection'}
            Send-Key $window 27
            Wait-Window $title -Closed
            Wait-HistoryWindowRelease $window
            if ($sample) {
                [Threading.Thread]::Sleep(105)
                $closed=Read-HistoryUsage $i 'closed'
                if ($i -eq 10){$warm=$closed}
            }
        }
        $script:stage="$tag/reduced-after-$Cycles"
        [Threading.Thread]::Sleep(2650)
        $settled=Read-HistoryUsage $Cycles 'settled'
        Assert-HistoryRoot
        if ($settled.visible -ne 0 -or [IO.Path]::Exists((Join-Path $directory 'output.png')) -or
            [IO.Directory]::GetFiles($directory,'.lexift-next-*.part').Length){throw 'retired preview leaked output'}
        $metrics=@{test=$stage;cycles=$Cycles;destroyed=2*$Cycles;gpu_observed=$gpuSamples;settled=$true}
        if ($null -ne $warm){
            foreach ($field in 'handles','threads','gdi','user','windows','private_bytes','working_set'){
                $metrics["delta_$field"]=$settled[$field]-$warm[$field]
            }
        }
        Write-Record 'checks.jsonl' $metrics
        if ($MeasureSuspend){Test-HistorySuspension}
    }finally{$query.Dispose()}
    Stop-HistorySession
}

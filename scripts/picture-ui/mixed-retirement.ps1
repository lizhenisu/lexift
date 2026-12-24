#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests
using namespace Lexift.TrayTest
using namespace System.Windows.Automation

# Hold native process handles across exit. A reused PID, a hidden HWND or
# the disappearance of a single GPU counter is never sufficient evidence.
function Get-MixedWorker {
    Confirm-PictureFixture
    $child=$proof.probe.Child()
    if (!$child -or $child -in $ownerId,$desktopSource.Pid,$PID) {throw 'unverified live pin worker'}
    $worker=[Diagnostics.Process]::GetProcessById($child)
    $leases.Add($worker)
    [void]$worker.SafeHandle
    if ($worker.HasExited -or $worker.StartTime -lt $proof.owner.StartTime -or
        $worker.MainModule.FileName -ine $executable -or $proof.probe.Child() -ne $worker.Id -or
        [Native]::Hash($executable) -cne $digest) {throw 'unverified live pin worker'}
    return $worker
}

function Read-MixedActor([Diagnostics.Process]$Actor) {
    $Actor.Refresh()
    if ($Actor.HasExited) {throw 'mixed owner not retained'}
    $gpu=$proof.gpu.Read($Actor.Id)
    $windows=[Lexift.Lifecycle.Desktop]::Count($Actor.Id)
    return @{threads=$Actor.Threads.Count;handles=[MixedProbe]::Handles($Actor.SafeHandle)
        cpu_ms=[long]$Actor.TotalProcessorTime.TotalMilliseconds
        gdi=[Lexift.Lifecycle.Desktop]::Objects($Actor,0);user=[Lexift.Lifecycle.Desktop]::Objects($Actor,1)
        windows=$windows.Total;visible=$windows.Visible;working=$Actor.WorkingSet64;private=$Actor.PrivateMemorySize64
        memory_instances=$gpu.MemoryInstances;engines=$gpu.EngineInstances;committed=$gpu.CommittedBytes
        dedicated=$gpu.DedicatedBytes;shared=$gpu.SharedBytes;counter_retry=$gpu.RetriedStatus}
}

function Write-MixedActive([string]$Point,[Diagnostics.Process]$Worker) {
    Confirm-PictureFixture
    if ($proof.probe.IconStatus() -ne 0 -or [TrayProbe]::Host($app.Id) -ne $proof.host -or
        $desktopSource.Closed -or $desktopSource.Pid -ne $desktopSource.Process.Id) {
        throw 'mixed retirement lost permission'
    }
    $client=Read-MixedActor $proof.owner
    $sourceActor=Read-MixedActor $desktopSource.Process
    $capture=$null
    if ($Worker) {
        if ($proof.probe.Child() -ne $Worker.Id){throw 'unverified live pin worker'}
        $capture=Read-MixedActor $Worker
        if ($capture.memory_instances -and $capture.committed -gt 0) {$proof.workerObserved=$true}
        if ($client.memory_instances -and $client.committed -gt 0) {$proof.ownerObserved=$true}
    } elseif ($proof.probe.Child() -or $client.visible) {throw 'mixed process remnants'}
    # The script and the synthetic source have independent handle and UIA
    # lifetimes. Keep both distinct from the verified application and WGC.
    Write-Record 'retirement.jsonl' @{test=$tag;point=$Point;app=$client;worker=$capture
        time_ms=$proof.duration.ElapsedMilliseconds
        source=$sourceActor;observer=(Read-MixedActor $proof.observer)}
}

function Confirm-MixedPending {
    Confirm-PictureFixture
    Assert-MixedPictureOwners
    $alive=@($targets|Where-Object {[Desktop]::Alive($ownerId,$_)}).Count
    if ($alive -lt $targets.Count-4 -or $proof.first.HasExited -or
        $proof.probe.Child() -ne $proof.first.Id -or !$editing -or
        (!$copy -and ![Desktop]::Owned($ownerId,$dialog))) {throw 'mixed owner not retained'}
    if ($copy -and (![Native]::Inspect((Join-Path $directory 'picture-copy-ready'),$false) -or
        [Native]::Inspect((Join-Path $directory 'picture-copy-timeout'),$false) -or
        [Native]::Inspect((Join-Path $directory 'picture-copy-cancelled'),$false))) {
        throw 'mixed publication changed'
    }
    Write-Record 'retirement.jsonl' @{test=$tag;point='pending';tracked=$targets.Count;alive=$alive
        editing=$editing;copy=$copy;preview=!$copy;through=$true;hidden=$true;text=$true;live=$true}
}

function Assert-MixedPublication {
    if ([Native]::Inspect($directory,$true) -cne $key) {throw 'changed image fixture'}
    $signals=@{}
    foreach ($signal in 'ready','cancelled','timeout') {
        $path=Join-Path $directory "picture-copy-$signal"
        $signals[$signal]=[bool][Native]::Inspect($path,$false)
        if ($signals[$signal] -and [IO.FileInfo]::new($path).Length -ne 0) {throw 'mixed publication changed'}
    }
    $files=@(Get-ChildItem -LiteralPath $directory -File -Force | Where-Object {
        $_.Extension -in '.tmp','.part','.png','.jpg','.jpeg' -or $_.Name -in 'capture-text.sha256','text-full','text-part'
    })
    if ($files.Count -or $signals.timeout -or $signals.ready -ne $copy -or $signals.cancelled -ne $copy) {
        throw 'mixed publication changed'
    }
}

function Confirm-MixedReceipt([bool]$Replaced,[bool]$Exited) {
    if ([Native]::Inspect($directory,$true) -cne $key -or
        [Native]::Inspect((Join-Path $directory 'live-retirement-arm'),$false) -cne $retirementArm) {
        throw 'mixed retirement lost permission'
    }
    $present=@{}
    foreach ($kind in 'closed','exit','unverified') {
        $path=Join-Path $directory "live-retirement-$kind"
        $present[$kind]=[bool][Native]::Inspect($path,$false)
        if ($present[$kind] -and [IO.FileInfo]::new($path).Length -ne 0) {
            throw 'mixed retirement lost permission'
        }
    }
    Write-Record 'retirement.jsonl' @{test=$tag;point='job-proof';evidence=$present}
    if ($present.unverified){throw 'mixed retirement was forced'}
    if ($present.closed -ne $Replaced -or $present.exit -ne $Exited) {
        throw 'mixed retirement proof missing'
    }
}

function Wait-MixedWindows([IntPtr[]]$Windows) {
    $timeout=[Diagnostics.Stopwatch]::StartNew()
    while (@($Windows|Where-Object {[Desktop]::Alive($ownerId,$_)}).Count) {
        if ($timeout.ElapsedMilliseconds -gt 2100) {throw 'owned window survived controlled shutdown'}
        [Threading.Thread]::Sleep(15)
    }
}

function Wait-MixedWorker([Diagnostics.Process]$Worker,[Diagnostics.Stopwatch]$Clock) {
    $done=$Worker.WaitForExit(1500)
    $exitCode=if ($done) {$Worker.ExitCode} else {$null}
    Write-Record 'retirement.jsonl' @{test=$tag;point='worker-stop';code=$exitCode
        elapsed_ms=$Clock.ElapsedMilliseconds;exited=$done}
    if (!$done -or $exitCode -ne 0) {throw 'mixed worker did not retire'}
}

function Read-MixedReleased([Diagnostics.Process]$Actor) {
    if (!$Actor.HasExited -or $Actor.ExitCode -ne 0){throw 'mixed process remnants'}
    $gpu=$proof.gpu.Read($Actor.Id)
    $window=[Lexift.Lifecycle.Desktop]::Count($Actor.Id)
    return @{windows=$window.Total;visible=$window.Visible;code=$Actor.ExitCode
        handles=[MixedProbe]::Handles($Actor.SafeHandle);memory_instances=$gpu.MemoryInstances
        engines=$gpu.EngineInstances;committed=$gpu.CommittedBytes;dedicated=$gpu.DedicatedBytes
        shared=$gpu.SharedBytes;counter_retry=$gpu.RetriedStatus}
}

function Wait-MixedRelease([switch]$WorkerOnly,[Diagnostics.Process]$CycleWorker) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $confirmed=0
    do {
        $actors=if ($CycleWorker) {@{cycle=(Read-MixedReleased $CycleWorker)}} else {
            @{first=(Read-MixedReleased $proof.first)}
        }
        $icon=$proof.probe.IconStatus()
        $hostNow=[TrayProbe]::Host($ownerId)
        if ($WorkerOnly) {
            Confirm-PictureFixture
            if ($icon -ne 0 -or $hostNow -ne $proof.host){throw 'changed mixed shell host'}
            $shellOk=$true
        } else {
            $actors.app=Read-MixedReleased $proof.owner
            if ($proof.second) {$actors.second=Read-MixedReleased $proof.second}
            $shellOk=$icon -lt 0 -and $hostNow -eq [IntPtr]::Zero
        }
        if ([TrayProbe]::Shell($false) -ne $proof.explorer){throw 'changed mixed shell host'}
        $remaining=@($actors.Values | Where-Object {$_.handles -or $_.windows -or $_.engines -or
            $_.memory_instances -or $_.committed -or $_.dedicated -or $_.shared})
        $child=$proof.probe.Child()
        if (!$remaining.Count -and !$child -and $shellOk) {++$confirmed} else {$confirmed=0}
        Write-Record 'retirement.jsonl' @{test=$tag;point='released';app_running=[bool]$WorkerOnly
            processes=$actors;child=[bool]$child;icon_status=$icon;tray_ok=$shellOk;stable=$confirmed
            elapsed_ms=$timer.ElapsedMilliseconds}
        if ($confirmed -eq 2) {return}
        [Threading.Thread]::Sleep(160)
    } while ($timer.ElapsedMilliseconds -lt 4500)
    throw 'mixed process remnants'
}

function Invoke-MixedTrayQuit {
    . (Join-Path $PSScriptRoot '../tray/notification.ps1')
    . (Join-Path $PSScriptRoot '../tray/menu.ps1')
    function Write-Step([string]$Name,[hashtable]$Details) {
        Write-Record 'retirement.jsonl' @{test=$tag;point=$Name;checks=$Details}
    }
    $locale=$Language
    $shortcut='Alt+Space'
    $hotkeyActive=$true
    $trayHost=$proof.host
    $script:trayOpened=[IntPtr]::Zero
    Wait-KeyState 65 $false
    Wait-KeyState 49 $false
    if (!$trayAnnotation){$rows['tray-capture.annotate']=$rows['tray-capture.annotate'][0..1]}
    if (!$trayCustom){$rows['tray-capture.custom']=$rows['tray-capture.custom'][0..1]}
    # No pin was closed yet. The static menu gets the three eligible
    # commands in catalog order, with Restore last pin still absent.
    $quitLabel=$rows['tray-app.quit']
    $rows.Remove('tray-app.quit')
    $rows['tray-pin.manage']=@('管理贴图','Manage pins')
    $rows['tray-pin.toggle-visibility']=@('隐藏或显示贴图','Hide or show pins')
    $rows['tray-pin.recover-input']=@('取消全部贴图穿透','Restore interaction on all pins')
    $rows['tray-app.quit']=$quitLabel
    if ($rows.Count -ne 17 -or [TrayProbe]::Shell($true) -ne [IntPtr]::Zero -or
        [TrayProbe]::Menu($ownerId,$trayHost) -ne [IntPtr]::Zero -or
        [Desktop]::Find($ownerId,(Get-TrayTitle)) -ne [IntPtr]::Zero -or
        [Desktop]::GetForegroundWindow() -ne $(if ($copy){$active}else{$dialog})) {
        throw 'mixed tray route not available'
    }
    try {
        $script:stage="$tag/notification"
        $probe=$desktopSource.TrayImage
        if (!$probe -or [IO.Path]::GetDirectoryName($probe) -ine $evidence -or
            [IO.Path]::GetFileName($probe) -cnotmatch '^desktop-probe-[0-9a-f]{32}\.exe$' -or
            [Native]::Hash($probe) -cne $desktopSource.TrayHash -or
            $desktopSource.Pid -ne $desktopSource.Process.Id) {
            throw 'unverified live pin worker'
        }
        [Pin]::ExposeTray($desktopSource.Process,$probe,[IntPtr[]]$desktopSource.Displays.Hwnd,
            $ownerId,$(if ($copy){$active}else{$dialog}))
        [void][Desktop]::DwmFlush()
        try { $expected=Wait-Notification }
        catch {
            # Diagnose the known Explorer chevron only. Never query the
            # name, contents or handle of an overlapping foreign window.
            if ($_.Exception.GetBaseException().Message -ceq 'no supported overflow control' -and
                [TrayProbe]::Shell($false) -eq $proof.explorer) {
                $chevron=[OrCondition]::new(
                    [PropertyCondition]::new([AutomationElement]::NameProperty,'显示隐藏的图标'),
                    [PropertyCondition]::new([AutomationElement]::NameProperty,'Show hidden icons'))
                $shellNode=[AutomationElement]::FromHandle($proof.explorer)
                $buttons=$shellNode.FindAll([TreeScope]::Descendants,$chevron)
                $diagnosis=@(foreach($node in $buttons) {
                    $b=$node.Current.BoundingRectangle
                    if ($b.IsEmpty) {continue}
                    $x=[int]($b.Left+$b.Width/2)
                    $y=[int]($b.Top+$b.Height/2)
                    $sourceCovered=@($desktopSource.Displays | Where-Object {
                        [TrayProbe]::Hit([IntPtr]$_.Hwnd,$x,$y)}).Count
                    $ownerCovered=@($targets | Where-Object {[TrayProbe]::Hit($_,$x,$y)}).Count
                    @{shell=[TrayProbe]::Hit($proof.explorer,$x,$y);source=$sourceCovered;owner=$ownerCovered
                        visible=!$node.Current.IsOffscreen;enabled=$node.Current.IsEnabled}
                })
                Write-Record 'occlusion.json' @{count=$buttons.Count;chevrons=$diagnosis}
            }
            throw
        }
        $selected=Find-Notification
        if (!$selected -or $selected.Shell -ne $expected.Shell -or
            !$selected.Bounds.Equals($expected.Bounds) -or [TrayProbe]::Host($ownerId) -ne $trayHost -or
            [TrayProbe]::Shell($false) -ne $proof.explorer -or $proof.probe.IconStatus() -ne 0) {
            throw 'mixed notification changed'
        }
        [TrayProbe]::PressIcon($ownerId,$trayHost,$selected.Shell,$selected.X,$selected.Y,$true)
        $popup=Wait-Window (Get-TrayTitle)
        Test-Popup $popup
        $script:stage="$tag/quit"
        Confirm-MixedPending
        Assert-MenuOwner $popup
        if ([TrayProbe]::Shell($false) -ne $proof.explorer -or $proof.probe.IconStatus() -ne 0) {
            throw 'mixed notification changed'
        }
        $proof.menu=$popup
        Write-Record 'retirement.jsonl' @{test=$tag;point='tray';rows=$rows.Count;manage=$true
            annotate_hint=$trayAnnotation;custom_hint=$trayCustom
            toggle=$true;recover=$true;restore=$false;overflow=$selected.Overflow;keyboard=!$zh}
        $proof.clock=[Diagnostics.Stopwatch]::StartNew()
        Select-Command $popup 4 -Keyboard:(!$zh)
        $script:stage="$tag/process"
        Confirm-Exit
    } finally {
        if ($script:trayOpened -ne [IntPtr]::Zero -and [TrayProbe]::Shell($false) -eq $proof.explorer) {
            Close-TrayOverflow $script:trayOpened
        }
        $script:trayOpened=[IntPtr]::Zero
    }
}

function Confirm-MixedQuiet {
    Confirm-PictureFixture
    Assert-MixedPublication
    foreach ($hwnd in $targets) {
        if ([Desktop]::Alive($ownerId,$hwnd)){throw 'unexpected mixed callbacks'}
    }
    foreach ($title in $pinTitle,$textTitle,$managerTitle,$popupTitle,$saveTitle,'Lexift Next') {
        if ([Desktop]::Find($ownerId,$title) -ne [IntPtr]::Zero) {throw 'unexpected mixed callbacks'}
    }
    if ($proof.probe.Child() -or $proof.probe.IconStatus() -ne 0 -or
        [TrayProbe]::Host($ownerId) -ne $proof.host){throw 'mixed process remnants'}
}

function Close-MixedOwners {
    $script:stage="$tag/drain"
    Confirm-MixedPending
    $pin=$hidden
    Assert-PinEdges -Hidden
    $retained=@($hidden)+@($heldEdges)
    $visible=@($targets|Where-Object {$_ -notin $retained})
    if ($retained.Count -ne 5 -or $visible.Count -ne 21){throw 'mixed picture group count'}
    [void](Set-CaptureDocument $desktopSource -Axis Vertical -Dpi $scale -Offset 311)
    # Close the editing owner while its receiver is pending. Queue the
    # other four visible owners immediately, without waiting for callbacks.
    $clock=[Diagnostics.Stopwatch]::StartNew()
    foreach ($window in $active,$ordinary,$through,$textWindow,$stream) {
        if (![Desktop]::Owned($ownerId,$window)){throw 'mixed owner not retained'}
        [Desktop]::Close($ownerId,$window)
    }
    Wait-MixedWorker $proof.first $clock
    Wait-PinMark 'picture-copy-cancelled'
    Wait-MixedWindows $visible
    [void](Wait-ImageSet 0)
    Assert-MixedPublication
    foreach ($window in $retained) {
        if (![Desktop]::Alive($ownerId,$window) -or [Desktop]::Owned($ownerId,$window)) {
            throw 'hidden pin became visible'
        }
    }
    $script:stage="$tag/hidden"
    Invoke-PictureAction 'pin.manage' 'pin manager'
    $manager=Wait-Window $managerTitle
    $tree=Wait-Controls $manager @('picture-manager','picture-manager-close')
    $ids=@($tree.Keys|Where-Object {$_ -match '^picture-row-[0-9]+$'})
    $label=if ($zh){'图片贴图'}else{'Image pin'}
    if ($ids.Count -ne 1 -or $tree[$ids[0]].name -cne $label -or
        !$tree["$($ids[0])-close"].enabled -or [Desktop]::Owned($ownerId,$hidden)) {
        throw 'mixed manager identity changed'
    }
    [void](Wait-Controls $manager @($ids[0]) @($ids[0]))
    Send-Key $manager 46
    Wait-Absent $manager @($ids[0])
    Wait-MixedWindows $retained
    Send-Key $manager 27
    Wait-MixedWindows @($manager)
    Wait-MixedRelease -WorkerOnly
    Confirm-MixedQuiet
    Write-MixedActive 'empty' $null
    if ($Settle) {Measure-MixedIdle 'empty'}
    Write-Record 'retirement.jsonl' @{test=$tag;point='drained';visible_group_retired=$visible.Count
        hidden_group_retired=$retained.Count;manager_retired=$true;cancelled=$true;late_outputs=0;
        owner_alive=$true;settled=[bool]$Settle}
}

function Measure-MixedIdle([string]$Prefix) {
    foreach ($sample in @(@(5700,5),@(56600,62),@(6300,68))) {
        [Threading.Thread]::Sleep($sample[0])
        Confirm-MixedQuiet
        Write-MixedActive "$Prefix-$($sample[1])s" $null
    }
}

function Start-NextLivePin([int]$Index) {
    $script:stage="$tag/rearm"
    [void](Set-CaptureDocument $desktopSource -Axis Clear -Dpi $scale)
    [void][Desktop]::DwmFlush()
    $pair=Open-Screen $scale
    Select-Block $pair 600 340 412 330
    Send-Key $pair.main 87 18
    $pin=Wait-ImagePin 412 330
    Wait-RegionClosed $pair
    [void](Wait-Controls $pin @('picture-stage'))
    [void][Desktop]::DwmFlush()
    Assert-PinEdges
    $proof.fresh=@($pin)+@($heldEdges)
    $proof.second=Get-MixedWorker
    if ($pin -in $targets -or !$proof.workers.Add($proof.second.Id) -or !$proof.first.HasExited) {
        throw 'mixed worker not replaced'
    }
    $one=Save-Client $pin "$tag-new-$Index"
    $color=if ($desktopSource.Displays[0].Hwnd -eq $desktopSource.Current.Hwnd){'29485F'}else{'55416E'}
    $base=$one.Count($color,3)
    if ($one.Width -ne 412 -or $one.Height -ne 330 -or $base -lt 412*330*0.70) {
        throw 'live source did not update again'
    }
    [void](Set-CaptureDocument $desktopSource -Axis Vertical -Dpi $scale -Offset 391)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $attempt=0
    do {
        if ($clock.ElapsedMilliseconds -gt 4100) {throw 'live source did not update again'}
        $two=Save-Client $pin "$tag-new-$Index-change-$attempt"
        ++$attempt
    } while ($base-$two.Count($color,3) -lt 412*330*0.015)
    if ($two.Width -ne 412 -or $two.Height -ne 330 -or
        [Desktop]::Find($ownerId,'Lexift Next') -ne [IntPtr]::Zero -or
        [Desktop]::Find($ownerId,$pinTitle) -ne $pin) {throw 'unexpected mixed callbacks'}
    Assert-MixedPublication
    Write-MixedActive 'replacement' $proof.second
    Confirm-MixedReceipt $true $false
    Write-Record 'retirement.jsonl' @{test=$tag;point='fresh';index=$Index;new_process=$true;new_owner=$true
        width=412;height=330;updated=$true;prior_publications=0}
}

function Close-ReopenedPin([int]$Index) {
    $script:stage="$tag/reclose"
    Confirm-PictureFixture
    $pin=$proof.fresh[0]
    if ($proof.fresh.Count -ne 5 -or ![Desktop]::Owned($ownerId,$pin) -or
        $proof.probe.Child() -ne $proof.second.Id) {throw 'mixed owner not retained'}
    # Keep the previous receipt in this nonce profile. Each new session
    # must produce a new, exclusive file before the next image is accepted.
    $file=Join-Path $directory 'live-retirement-closed'
    $next=Join-Path $directory "live-retirement-closed-$Index"
    $id=[Native]::Inspect($file,$false)
    if (!$id -or [Native]::Inspect($next,$false) -or [IO.FileInfo]::new($file).Length -ne 0 -or
        [Native]::Inspect($directory,$true) -cne $key) {throw 'mixed retirement lost permission'}
    [IO.File]::Move($file,$next,$false)
    if ([Native]::Inspect($next,$false) -cne $id -or [Native]::Inspect($file,$false) -or
        [Native]::Inspect($directory,$true) -cne $key) {throw 'mixed retirement lost permission'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Close($ownerId,$pin)
    Wait-MixedWorker $proof.second $clock
    Wait-MixedWindows $proof.fresh
    Wait-MixedRelease -WorkerOnly -CycleWorker $proof.second
    Confirm-MixedQuiet
    Write-MixedActive 'cycle-empty' $null
    Write-Record 'retirement.jsonl' @{test=$tag;point='cycle-closed';index=$Index;windows=5;archived=$true}
    $proof.second.Dispose()
    [void]$leases.Remove($proof.second)
    $proof.second=$null
    $proof.fresh=@()
}

function Invoke-MixedRetirement {
    if ($case -eq 'mixedDrain') {
        Close-MixedOwners
        for ($round=1;$round -lt $ReopenCount;$round++) {
            Start-NextLivePin $round
            Close-ReopenedPin $round
        }
        if ($Settle -and $ReopenCount -gt 1) {Measure-MixedIdle 'cycle'}
        Start-NextLivePin $ReopenCount
        $script:stage="$tag/release"
        Set-TestFocus
        $proof.menu=Open-HotPanel 32
        $proof.clock=[Diagnostics.Stopwatch]::StartNew()
        Invoke-PanelCommand $proof.menu 'quit' 'app.quit'
        Confirm-Exit
        Wait-MixedWorker $proof.second $proof.clock
    } else {
        Invoke-MixedTrayQuit
        Wait-MixedWorker $proof.first $proof.clock
    }
    $exitMs=$proof.clock.ElapsedMilliseconds
    $script:stage="$tag/released"
    Wait-KeyState 32 $true
    Wait-KeyState 83 $true
    Wait-KeyState 87 $true
    if ($case -in 'mixedTrayEdit','mixedTrayPreview') {
        Wait-KeyState 65 $trayAnnotation
        Wait-KeyState 49 $trayCustom
        Write-Record 'retirement.jsonl' @{test=$tag;point='bindings'
            annotate_free=$trayAnnotation;custom_free=$trayCustom}
    }
    $all=$targets+@($proof.menu)+$proof.fresh
    Wait-MixedWindows $all
    Assert-MixedPublication
    Wait-MixedRelease
    [void](Set-CaptureDocument $desktopSource -Axis Vertical -Dpi $scale -Offset 428)
    Assert-MixedPublication
    Confirm-MixedReceipt ($case -eq 'mixedDrain') $true
    Write-Record 'retirement.jsonl' @{test=$tag;point='complete';app_exit=0;upper_ms=$exitMs
        workers=$proof.workers.Count;tracked_windows=($all.Count+5*($ReopenCount-1));shell_retired=$true
        app_keys_free=2;selection_key_free=$true;source_retained=$true;cancelled=$copy;artifacts=0;
        owner_gpu_observed=$proof.ownerObserved;worker_gpu_observed=$proof.workerObserved}
    if (!$proof.ownerObserved -or !$proof.workerObserved){throw 'unavailable mixed GPU observation'}
}

function Test-MixedRetirement {
    $script:stage="$tag/retirement"
    Confirm-PictureFixture
    $ownerId=$app.Id
    $leases=[Collections.Generic.List[IDisposable]]::new()
    try {
        $trayHost=[TrayProbe]::Host($ownerId)
        $shell=[TrayProbe]::Shell($false)
        if ($shell -eq [IntPtr]::Zero -or $trayHost -eq [IntPtr]::Zero -or
            [TrayProbe]::Registered($ownerId,$trayHost).Width -le 0) {throw 'missing mixed tray icon'}
        $owner=[Diagnostics.Process]::GetProcessById($ownerId)
        $leases.Add($owner)
        [void]$owner.SafeHandle
        $observer=[Diagnostics.Process]::GetCurrentProcess()
        $leases.Add($observer)
        $gpu=[Lexift.Lifecycle.GpuCounters]::new()
        $leases.Add($gpu)
        $proof=@{owner=$owner;observer=$observer;gpu=$gpu;host=$trayHost;explorer=$shell
            probe=[MixedProbe]::new($ownerId,$trayHost);first=$null;second=$null;fresh=@()
            ownerObserved=$false;workerObserved=$false;duration=[Diagnostics.Stopwatch]::StartNew()
            workers=[Collections.Generic.HashSet[int]]::new()}
        $proof.first=Get-MixedWorker
        [void]$proof.workers.Add($proof.first.Id)
        Confirm-MixedReceipt $false $false
        Write-MixedActive 'live' $proof.first
        Test-MixedPictureShutdown
    } finally {
        foreach ($lease in $leases){$lease.Dispose()}
    }
}

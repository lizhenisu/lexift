using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.TrayTest

# Only inspect our previously verified host and its private source worker.
# Retain the icon identifier across destruction of its window. Registered()
# alone returns an empty rectangle once the HWND is gone, without asking Shell.
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')
Add-Type -Path (Join-Path $PSScriptRoot '../lifecycle/Counters.cs')
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
namespace Lexift.Recording {
    public sealed class QuitProbe {
        [StructLayout(LayoutKind.Sequential)]
        struct IconId { public uint size; public IntPtr window; public uint id; public Guid guid; }
        [StructLayout(LayoutKind.Sequential)]
        struct Rect { public int x, y, right, bottom; }
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint owner);
        [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref IconId icon, out Rect rect);
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool GetProcessHandleCount(SafeProcessHandle process, out uint count);
        readonly uint pid;
        IconId icon;
        public QuitProbe(uint pid, IntPtr host) {
            if (pid == 0 || GetWindowThreadProcessId(host, out uint owner) == 0 || owner != pid)
                throw new InvalidOperationException("unverified tray owner");
            this.pid = pid;
            icon = new IconId { size = (uint)Marshal.SizeOf<IconId>(), window = host, id = 1 };
        }
        public int IconStatus() {
            if (GetWindowThreadProcessId(icon.window, out uint owner) != 0 && owner != pid)
                throw new InvalidOperationException("tray window reused");
            return Shell_NotifyIconGetRect(ref icon, out var rect);
        }
        public static uint Handles(SafeProcessHandle process) {
            if (!GetProcessHandleCount(process, out uint count))
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
            return count;
        }
    }
}
'@

function Start-RecordingQuitProof {
    $script:stage='quit-identity'
    Confirm-DisposableHost
    if ([IO.File]::ReadAllText((Join-Path $directory 'context')) -cne 'empty' -or
        $exports -cne (Join-Path $root "target/m15/dialog/$identity")){throw 'invalid quit profile'}
    $tray=[TrayProbe]::Host($app.Id)
    if ([TrayProbe]::Registered($app.Id,$tray).Width -le 0){throw 'missing private icon'}
    $gpu=[Lexift.Lifecycle.GpuCounters]::new()
    $leases.Add($gpu)
    $owner=[Diagnostics.Process]::GetProcessById($app.Id)
    $leases.Add($owner)
    [void]$owner.SafeHandle
    $script:quitProof=@{
        owner=$owner;worker=$null;name=$app.ProcessName;gpu=$gpu;tray=$tray
        icon=[Lexift.Recording.QuitProbe]::new($owner.Id,$tray)
        clip=$null;clip_id=$null;sealed=$null;stage_id=$null;final_id=$null
        target=(Join-Path $exports $(if ($Gif){'Lexift Next.gif'}else{'Lexift Next.mp4'}))
    }
    if ($quitProof.icon.IconStatus() -ne 0){throw 'unregistered private icon'}
}

function Read-QuitResources([Diagnostics.Process]$Process) {
    $Process.Refresh()
    $memory=$quitProof.gpu.Read($Process.Id)
    $windows=[Lexift.Lifecycle.Desktop]::Count($Process.Id)
    return @{pid=$Process.Id;handles=$Process.HandleCount;threads=$Process.Threads.Count
        visible=$windows.Visible;windows=$windows.Total;gpu_instances=$memory.MemoryInstances
        gpu_bytes=$memory.CommittedBytes;engines=$memory.EngineInstances}
}

function Get-QuitLease([string]$Path) {
    $key=[Native]::Inspect($Path,$false)
    if (!$key){throw 'missing active file'}
    try {
        [IO.File]::Open($Path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::None).Dispose()
    } catch {
        if (($_.Exception.GetBaseException().HResult -band 0xffff) -ne 32 -or
            [Native]::Inspect($Path,$false) -cne $key){throw}
        return $key
    }
    throw 'active file admitted an exclusive reader'
}

function Confirm-QuitRecordingSeal {
    $script:stage='quit-seal'
    $clip=Get-SyntheticSource
    $key=Get-QuitLease $clip
    if ($quitProof.clip -and ($quitProof.clip -cne $clip -or $quitProof.clip_id -cne $key)){
        throw 'recording file changed at quit'
    }
    $quitProof.clip=$clip
    $quitProof.clip_id=$key
    $read=[IO.File]::Open($clip,'Open','Read',([IO.FileShare]::Read -bor [IO.FileShare]::Delete))
    try {
        if ([Native]::FileIdentity($read.SafeFileHandle) -cne $key -or $read.Length -lt 512 -or $read.Length -gt 64MB){throw 'unexpected sealed recording'}
        $quitProof.sealed=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($read))
        Write-Record 'quit.jsonl' @{step='sealed';pid=$app.Id;digest=$quitProof.sealed;bytes=$read.Length}
    } finally {$read.Dispose()}
}

function Read-QuitProgress([IntPtr]$Window) {
    $buttons=Read-RecordControls $Window
    switch ($QuitDuring) {
        'Recording' {
            if ($buttons['record-pause'].name -match '暂停|Pause' -and $buttons['record-finish'].enabled -and
                $buttons['record-time'].name -match '^(录制中|Recording) 00:(\d\d)$'){return [int]$Matches[2]}
        }
        'Playing' {
            if ($buttons['video-play'].name -match '暂停|Pause' -and
                $buttons['video-position'].name -match '^00:(\d\d)\.(\d{3}) / '){
                return [int]$Matches[1]*1000+[int]$Matches[2]
            }
        }
        'Export' {
            if ($buttons['video-cancel-save'].enabled -and
                $buttons['video-progress'].name -match '^(正在生成 GIF|Encoding GIF)\s+(\d{1,2})%$'){
                return [int]$Matches[2]
            }
        }
    }
    throw 'media activity stopped before the guarded quit'
}

function Read-QuitSurface([IntPtr]$Window) {
    $rect=[Desktop]::Client($app.Id,$Window)
    $left=$desktopSource.Current.X+8
    $top=$desktopSource.Current.Y+4
    $dx=[Math]::Min($rect.Right,$left+640)-[Math]::Max($rect.Left,$left)
    $dy=[Math]::Min($rect.Bottom,$top+360)-[Math]::Max($rect.Top,$top)
    # Geometry and affinity only. Never capture an unverified desktop or
    # change a display affinity to make an otherwise blocked image readable.
    return @{dpi=[Desktop]::GetDpiForWindow($Window);overlap=[Math]::Max(0,$dx)*[Math]::Max(0,$dy)
        affinity=[Lexift.Recording.Host]::Affinity($app.Id,$Window)}
}

function Test-RecordingQuitGuard([IntPtr]$Window,[switch]$CancelExport) {
    $previousStage=$script:stage
    $script:stage='quit-active'
    Confirm-DisposableHost
    $worker=$null
    if ($QuitDuring -eq 'Recording') {
        $quitProof.clip=Get-SyntheticSource
        $quitProof.clip_id=Get-QuitLease $quitProof.clip
        $images=@([Diagnostics.Process]::GetProcessesByName($quitProof.name))
        foreach ($image in $images){$leases.Add($image)}
        $workers=@($images | Where-Object Id -ne $app.Id)
        if ($workers.Count -ne 1 -or $workers[0].HasExited -or $workers[0].MainModule.FileName -ine $executable -or
            $workers[0].StartTime -lt $app.StartTime){throw 'ambiguous private capture worker'}
        $quitProof.worker=$workers[0]
        [void]$quitProof.worker.SafeHandle
        $worker=Read-QuitResources $quitProof.worker
    }
    Write-Record 'quit.jsonl' @{step='active';phase=$QuitDuring;owner=(Read-QuitResources $app);worker=$worker
        profile=$identity;sha256=$executableHash}
    $script:stage='quit-panel'
    if ([Desktop]::GetForegroundWindow() -eq $Window){$panel=Open-HotPanel -Owner $Window}
    else{Set-TestFocus;$panel=Open-HotPanel}
    [Desktop]::Unicode($app.Id,$panel,'quit')
    $tree=Wait-Controls $panel @('app.quit','panel-search')
    if (!$tree['app.quit'].enabled -or !$tree['panel-search'].focused -or
        [Desktop]::FindExcept($app.Id,'Lexift Next',$panel) -ne [IntPtr]::Zero){throw 'ambiguous quit command'}
    $script:stage='quit-source'
    if ($QuitDuring -eq 'Export') {
        # Arm the search first. Never submit a late command after publishing.
        Wait-RecordControl $Window 'video-progress' '^(正在生成 GIF|Encoding GIF)'|Out-Null
        $staged=@([IO.Directory]::GetFileSystemEntries($exports))
        if ($staged.Count -ne 1 -or [IO.Path]::GetFileName($staged[0]) -cnotmatch '^\.lexift-next-[A-Za-z0-9_-]{16}\.tmp\.gif$'){
            throw 'expected one unpublished GIF'
        }
        $quitProof.stage_id=Get-QuitLease $staged[0]
    }
    if ((Get-QuitLease $quitProof.clip) -cne $quitProof.clip_id){throw 'lost original file'}
    $surfaces=@{owner=(Read-QuitSurface $Window);panel=(Read-QuitSurface $panel)}
    $before=Read-QuitProgress $Window
    $timer=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($app.Id,$panel,13,0)
    $script:stage='quit-refused'
    do {
        if ($timer.ElapsedMilliseconds -gt 1600 -or $app.HasExited){throw 'quit protection missing'}
        $tip=[Desktop]::FindExcept($app.Id,'Lexift Next',$panel)
        if ($tip -ne [IntPtr]::Zero){break}
        [Threading.Thread]::Sleep(8)
    } while ($true)
    $tipText=(Wait-Controls $tip @('tip-status'))['tip-status'].name
    $expected=if ($Language -eq 'zh'){'请先完成或取消录屏再退出。'}else{'Finish or cancel the recording before quitting.'}
    if ($tipText -cne $expected -or ![TrayProbe]::IsPassiveHint($app.Id,$tip) -or
        !([Lexift.Background.Source]::GetWindowLongW($tip,-20) -band 0x20) -or
        $tip -eq [Desktop]::GetForegroundWindow()){throw 'wrong or activating quit notice'}
    $elapsed=$timer.ElapsedMilliseconds
    $script:stage='quit-preserved'
    $quitProof.notice=$tip
    $surfaces.notice=Read-QuitSurface $tip
    $surfaces.preserved=Read-QuitSurface $Window
    Write-Record 'quit-surfaces.json' $surfaces
    if ((Get-QuitLease $quitProof.clip) -cne $quitProof.clip_id -or
        ($quitProof.stage_id -and (Get-QuitLease $staged[0]) -cne $quitProof.stage_id)){
        throw 'media changed on blocked quit'
    }
    $after=Read-QuitProgress $Window
    if ($CancelExport){[Desktop]::Close($app.Id,$Window)}
    if ($quitProof.icon.IconStatus() -ne 0 -or ($quitProof.worker -and $quitProof.worker.HasExited)){
        throw 'lost tray or writer'
    }
    # Clear the query and dismiss the same search panel. A lost target stops
    # input immediately. Do not deliver Escape to the preview or the toolbar.
    foreach($i in 1,2){
        if (![Desktop]::Owned($app.Id,$panel)){break}
        if ($i -eq 2){Wait-Controls $panel @('panel-search','app.settings')|Out-Null}
        Send-Key $panel 27
    }
    # Two Escape presses request dismissal. The UI thread can be presenting
    # a video frame when the second message arrives. Observe the same HWND
    # until WM_NCDESTROY instead of assuming synchronous destruction.
    $dismissed=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::Alive($app.Id,$panel)) {
        if ($app.HasExited -or $dismissed.ElapsedMilliseconds -gt 1600) {
            throw 'quit search panel remained open'
        }
        [Threading.Thread]::Sleep(10)
    }
    if ($QuitDuring -eq 'Recording') {
        Wait-RecorderHotkeys $false
        while ($after -eq $before) {
            if ($timer.ElapsedMilliseconds -gt 1800){throw 'recording stalled during quit'}
            [Threading.Thread]::Sleep(35)
            $after=Read-QuitProgress $Window
        }
    }
    if ($QuitDuring -eq 'Playing') {
        Wait-RecordControl $Window 'video-play' '暂停|Pause'|Out-Null
        $after=Read-QuitProgress $Window
        if ($after -le $before){throw 'playback stalled during quit'}
    }
    Write-Record 'quit.jsonl' @{step='blocked';phase=$QuitDuring;pid=$app.Id;language=$Language
        active_before=$before;active_after=$after;notice_ms=$elapsed;notice_passive=$true
        clip_held=$true;stage_held=[bool]$quitProof.stage_id;tray=$true;cancel=[bool]$CancelExport;surfaces=$surfaces}
    Write-Record 'review.jsonl' @{step='quit-blocked';phase=$QuitDuring;pid=$app.Id}
    $script:stage=$previousStage
}

function Wait-RecordingQuitNotice {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::Alive($app.Id,$quitProof.notice)) {
        if ($app.HasExited -or $watch.ElapsedMilliseconds -gt 4200){throw 'recording notice remained visible'}
        [Threading.Thread]::Sleep(30)
    }
}

function Read-QuitProduct {
    Assert-RecordReleased
    if ([IO.Directory]::GetFileSystemEntries($exports).Length -ne 1){throw 'unreleased temporary output'}
    $file=$quitProof.target
    $key=[Native]::Inspect($file,$false)
    if (!$key -or ($quitProof.final_id -and $quitProof.final_id -cne $key) -or
        ($Gif -and $quitProof.stage_id -cne $key)){throw 'recording product was replaced'}
    $quitProof.final_id=$key
    $reader=[IO.File]::Open($file,'Open','Read','None')
    try{
        if ([Native]::FileIdentity($reader.SafeFileHandle) -cne $key -or
            $reader.Length -lt 512 -or $reader.Length -gt 64MB){throw 'unexpected quit output'}
        $digest=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($reader))
    } finally {$reader.Dispose()}
    if (!$Gif -and $digest -cne $quitProof.sealed){throw 'preserved recording changed'}
    return $digest
}

function Confirm-QuitRecordingRelease {
    $script:stage='quit-ready'
    Confirm-DisposableHost
    Wait-RecorderHotkeys $true
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while ([Lexift.Lifecycle.Desktop]::Count($app.Id).Visible) {
        if ($app.HasExited -or $watch.ElapsedMilliseconds -gt 4500){throw 'visible recording windows'}
        [Threading.Thread]::Sleep(30)
    }
    $workerCode=$null
    if ($quitProof.worker){
        if (!$quitProof.worker.WaitForExit(1200) -or $quitProof.worker.ExitCode -ne 0){throw 'source exit failed'}
        $workerCode=$quitProof.worker.ExitCode
    }
    if ($quitProof.icon.IconStatus() -ne 0 -or [TrayProbe]::Host($app.Id) -ne $quitProof.tray){
        throw 'tray lost before normal exit'
    }
    Write-Record 'quit.jsonl' @{step='ready';owner=(Read-QuitResources $app);worker_exit=$workerCode
        digest=(Read-QuitProduct);clip_retired=$true;tray=$true}
    $quitProof.watch=[Diagnostics.Stopwatch]::StartNew()
    $script:stage='quit-normal'
}

function Read-ExitSample([Diagnostics.Process]$Process) {
    if (!$Process.HasExited -or $Process.ExitCode -ne 0){throw 'unexpected recording process exit'}
    $gpu=$quitProof.gpu.Read($Process.Id)
    $count=[Lexift.Lifecycle.Desktop]::Count($Process.Id)
    $handles=[Lexift.Recording.QuitProbe]::Handles($Process.SafeHandle)
    return @{pid=$Process.Id;code=$Process.ExitCode;handles=$handles;windows=$count.Total
        gpu_instances=$gpu.MemoryInstances;engines=$gpu.EngineInstances;gpu_bytes=$gpu.CommittedBytes}
}

function Confirm-RecordingProcessExit {
    $script:stage='quit-released'
    $exitMs=$quitProof.watch.ElapsedMilliseconds
    $checks=0
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do{
        $images=@([Diagnostics.Process]::GetProcessesByName($quitProof.name))
        $threads=0
        try{
            foreach ($image in $images){
                if (!$image.HasExited){
                    if ($image.MainModule.FileName -ine $executable){throw 'unexpected image identity'}
                    $threads+=$image.Threads.Count
                }
            }
        } finally {foreach ($entry in $images){$entry.Dispose()}}
        $owner=Read-ExitSample $quitProof.owner
        $worker=if ($quitProof.worker){Read-ExitSample $quitProof.worker}
        $actors=if ($worker){$owner;$worker}else{$owner}
        $left=@($actors | Where-Object {$_.handles -or $_.windows -or $_.gpu_instances -or $_.engines})
        $icon=$quitProof.icon.IconStatus()
        $gone=[TrayProbe]::Host($owner.pid) -eq [IntPtr]::Zero
        if (!$images.Count -and !$left.Count -and $icon -lt 0 -and $gone){$checks++}else{$checks=0}
        Write-Record 'quit.jsonl' @{step='exit';owner=$owner;worker=$worker;processes=$images.Count;threads=$threads
            shell_retired=$gone;icon_status=$icon;exit_ms=$exitMs;check_ms=$timer.ElapsedMilliseconds
            host_keys=$recordingHostKeys.Count;record_keys=2;digest=(Read-QuitProduct)}
        if ($checks -eq 2){return}
        [Threading.Thread]::Sleep(160)
    }while($timer.ElapsedMilliseconds -lt 4500)
    throw 'recording process resources remained after exit'
}

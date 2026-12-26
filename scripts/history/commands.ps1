using namespace Lexift.Appearance
using namespace Lexift.Installation

. (Join-Path $PSScriptRoot '../preferences/confirm.ps1')

function Assert-CommandState {
    param([ValidateSet('guide','live','crash','restart','settings','empty','quit')][string]$Phase,[switch]$BeforeFault)
    $script:stage="$tag/data-$Phase"
    Assert-HistoryRoot
    if ($kind -cne 'commands' -or [Lexift.Installation.Native]::Inspect($database,$false) -cne $databaseKey){
        throw 'command database identity changed'
    }
    $info=python -I -B $inspector $Phase $identity|ConvertFrom-Json
    if ($LASTEXITCODE -or $null -eq $info){throw 'stored command invariants failed'}
    $result=@{test=$stage;sqlite=$true}
    if($Phase -ne 'crash'){$result.records=$info.rows}
    if($Phase -ne 'live'){
        if ($info.diagnostics -ne [int](!$BeforeFault)) {throw 'unexpected settings diagnostic count'}
        $result.diagnostics=$info.diagnostics
        $result.files=$info.files
        $result.scanned=$info.scanned
    }
    if($Phase -eq 'crash'){
        if($info.commits -lt 1){throw 'no committed WAL frame'}
        $result.commits=$info.commits
    }
    Write-Record 'checks.jsonl' $result
    if ($Phase -eq 'crash' -and $RapidCommands -and $info.commits -ne 1){throw 'double activation committed multiple times'}
}

function Start-CommandSnapshot {
    param([switch]$Writer)
    $probeMode=if ($Writer){'writer'}else{'reader'}
    $script:stage="$tag/open-$probeMode"
    Assert-HistoryRoot
    if ($kind -cne 'commands' -or [Lexift.Installation.Native]::Inspect($database,$false) -cne $databaseKey){
        throw 'command database identity changed'
    }
    $probe=[Diagnostics.Process]::new()
    $start=$probe.StartInfo
    $start.FileName=(Get-Command python -CommandType Application|Select-Object -First 1).Source
    $start.UseShellExecute=$false
    $start.CreateNoWindow=$true
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardInput=$true
    foreach($arg in '-I','-B',$inspector,$probeMode,$identity){$start.ArgumentList.Add($arg)}
    $started=$false
    try {
        $started=$probe.Start()
        if(!$started){throw 'could not launch SQLite probe'}
        $ready=$probe.StandardOutput.ReadLineAsync()
        $expected=if ($Writer){'writer-open'}else{'snapshot-open'}
        if (!$ready.Wait(4000) -or $ready.Result -cne $expected){throw 'SQLite probe did not start'}
        return $probe
    }catch{
        if($started -and !$probe.HasExited){$probe.Kill();[void]$probe.WaitForExit(2000)}
        $probe.Dispose()
        throw
    }
}

# Measure the actual search and command target before submitting, after the
# notification animation, and again once a real close click has retired it.
function Read-CommandTargets([IntPtr]$Panel, [switch]$Alert) {
    $ids=@('panel-search','app.toggle-theme')
    if ($Alert) { $ids+=@('app-feedback','app-feedback-close') }
    $tree=Wait-Controls $Panel $ids
    $rect=[Desktop]::Client($app.Id,$Panel)
    $result=[ordered]@{width=$rect.Width;height=$rect.Height;focused=$tree['panel-search'].focused}
    foreach ($id in $ids) {
        $control=$tree[$id]
        $result[$id]=@($control.x,$control.y,$control.width,$control.height)
    }
    return $result
}

function Invoke-CommandWithAlert([IntPtr]$Panel) {
    [Desktop]::Unicode($app.Id,$Panel,'toggle')
    Wait-Absent $Panel @('app.settings','app.guide')
    [Threading.Thread]::Sleep(100)
    $baseline=Read-CommandTargets $Panel
    Send-Key $Panel 13
    return $baseline
}

function Assert-CommandAlert([IntPtr]$Panel, $Baseline, [string]$Case) {
    [Threading.Thread]::Sleep(400)
    $active=Read-CommandTargets $Panel -Alert
    Save-Client $Panel "$tag-$Case"|Out-Null
    Write-Record 'layout.jsonl' @{test="$tag/$Case";before=$Baseline;during=$active}
    $row=$active['app.toggle-theme']
    foreach ($id in 'app-feedback','app-feedback-close') {
        $box=$active[$id]
        if ($box[1] -lt ($row[1]+$row[3]) -or $box[0] -lt 0 -or $box[3] -le 0 -or
            ($box[0]+$box[2]) -gt $active.width -or ($box[1]+$box[3]) -gt $active.height) {
            throw 'notice obscured a command or escaped the panel'
        }
    }
    Invoke-Control $Panel 'app-feedback-close'
    Wait-Absent $Panel @('app-feedback','app-feedback-close')
    [Threading.Thread]::Sleep(100)
    $after=Read-CommandTargets $Panel
    Write-Record 'layout.jsonl' @{test="$tag/$Case";after=$after}
    if (!$Baseline.focused -or !$active.focused -or !$after.focused -or $after.height -ne $Baseline.height) {
        throw 'search focus or panel height did not recover'
    }
    foreach ($snapshot in $active,$after) {
        foreach ($id in 'panel-search','app.toggle-theme') {
            if (($snapshot[$id] -join ',') -cne ($Baseline[$id] -join ',')) {
                throw 'search or command geometry changed'
            }
        }
    }
}

function Test-CommandContention([IntPtr]$Settings){
    $configWatch=$null
    $writer=Start-CommandSnapshot -Writer
    $held=[Diagnostics.Stopwatch]::StartNew()
    $count=if($locale -eq 'zh'){'已记录 1 条命令'}else{'1 recorded command'}
    try {
        $script:stage="$tag/busy-record"
        $configWatch=[Lexift.HistoryTests.ConfigPublications]::new($directory)
        $panel=Open-HotPanel 32 $Settings
        $timer=[Diagnostics.Stopwatch]::StartNew()
        $baseline=Invoke-CommandWithAlert $panel
        $message=if($locale -eq 'zh'){'操作已完成，最近使用记录未保存。'}else{"Action completed. Couldn’t save recent activity."}
        Wait-Text $panel 'app-feedback' $message
        $recordMs=$timer.ElapsedMilliseconds
        Wait-TestValue $(if ($mode -eq 'dark'){'theme = "light"'}else{'theme = "dark"'})
        Assert-CommandAlert $panel $baseline 'busy-record'
        Send-Key $panel 27
        [void](Wait-Controls $panel @('app.settings','app.guide'))
        Send-Key $panel 27
        Assert-MainWindow $Settings
        Wait-Text $Settings 'history-count' $count
        $script:stage="$tag/busy-clear"
        $confirm=if($locale -eq 'zh'){'清空记录'}else{'Clear history'}
        $timer.Restart()
        Submit-Dialog $Settings 'history-clear' $confirm
        $message=if($locale -eq 'zh'){'无法清空最近记录，请稍后重试。'}else{"Couldn’t clear recent commands. Try again shortly."}
        Wait-Text $Settings 'app-feedback' $message
        $clearMs=$timer.ElapsedMilliseconds
        Wait-Text $Settings 'history-count' $count
        Save-Client $Settings "$tag-busy-clear"|Out-Null
        if ($recordMs -ge 3000 -or $clearMs -ge 3000){throw 'history contention stalled unrelated operations'}
        # Hold the writer beyond both actions, past SQLite's typical default
        # timeout. Neither a pending clear nor a delayed toggle may escape.
        $remaining=5500-$held.ElapsedMilliseconds
        if ($remaining -gt 0){[Threading.Thread]::Sleep([int]$remaining)}
        Wait-Text $Settings 'history-count' $count
        Wait-TestValue $(if ($mode -eq 'dark'){'theme = "light"'}else{'theme = "dark"'})
        Assert-HistoryRoot
        if ($writer.HasExited -or [Lexift.Installation.Native]::Inspect($database,$false) -cne $databaseKey){
            throw 'writer exited early or database changed'
        }
        $writer.StandardInput.WriteLine('release')
        $writer.StandardInput.Close()
        if (!$writer.WaitForExit(4000) -or $writer.ExitCode -ne 0){throw 'writer verification failed'}
        Write-Record 'checks.jsonl' @{test="$tag/locked-theme";publications=$configWatch.Count}
        if ($configWatch.Count -ne 1){throw 'theme had unexpected side effects during contention'}
    } finally {
        if ($null -ne $configWatch){$configWatch.Dispose()}
        if(!$writer.HasExited){$writer.Kill();[void]$writer.WaitForExit(2500)}
        $writer.Dispose()
    }
    Write-Record 'checks.jsonl' @{test="$tag/busy";record_ms=$recordMs;clear_ms=$clearMs;held_ms=$held.ElapsedMilliseconds}
    Assert-CommandState 'guide'
}

function Stop-CommandAbruptly([IntPtr]$Settings){
    $script:stage="$tag/controlled-interruption"
    Assert-HistoryRoot
    $ready=Join-Path $directory 'ready'
    if ($kind -cne 'commands' -or $app.HasExited -or
        ![Lexift.Appearance.Desktop]::Owned($app.Id,$Settings) -or [Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $Settings -or
        ![Lexift.Installation.Native]::Inspect($ready,$false) -or [IO.File]::ReadAllText($ready) -cne [string]$app.Id -or
        $app.MainModule.FileName -ine $executable -or [Lexift.Installation.Native]::Hash($executable) -cne $hash){
        throw 'refusing to interrupt an unverified process'
    }
    # This exact process object was created by Start-HistoryWindow in this
    # run. Neither a process name nor an externally supplied PID is accepted.
    $app.Kill()
    if (!$app.WaitForExit(4500)){throw 'synthetic app did not exit'}
    $app.Dispose()
    $script:app=$null
    Wait-KeyState 32 $true
    Wait-KeyState 65 (!$BusyAnnotation)
}

function Test-RejectedCommand([IntPtr]$Settings){
    $script:stage="$tag/failed-command"
    Assert-HistoryRoot
    $before=[Lexift.Installation.Native]::Hash($configuration)
    $key=[Lexift.Installation.Native]::Inspect($configuration,$false)
    $guard=[IO.File]::Open($configuration,'Open','Read','Read')
    try {
        if ([Lexift.Installation.Native]::FileIdentity($guard.SafeFileHandle) -cne $key){throw 'changed settings identity'}
        $panel=Open-HotPanel 32 $Settings
        $baseline=Invoke-CommandWithAlert $panel
        $message=if($locale -eq 'zh'){'设置未能保存。请检查文件权限后重试。'}else{"Couldn’t save this setting. Check file permissions and try again."}
        Wait-Text $panel 'app-feedback' $message
        Assert-CommandAlert $panel $baseline 'refused'
        Send-Key $panel 27
        [void](Wait-Controls $panel @('app.settings','app.guide'))
        Send-Key $panel 27
        Assert-MainWindow $Settings
    }finally{$guard.Dispose()}
    if ([Lexift.Installation.Native]::Hash($configuration) -cne $before){throw 'failed command persisted'}
    Assert-CommandState 'guide'
    Write-Record 'checks.jsonl' @{test="$tag/failed-command";settings_preserved=$true;history_preserved=$true}
}

function Invoke-CommandDoubleClick([IntPtr]$Panel){
    $script:stage="$tag/double-activation"
    [Lexift.Appearance.Desktop]::Unicode($app.Id,$Panel,'toggle')
    Wait-Absent $Panel @('app.settings')
    $button=(Wait-Controls $Panel @('app.toggle-theme'))['app.toggle-theme']
    $box=[Lexift.Appearance.Desktop]::Client($app.Id,$Panel)
    $x=[int]($box.Left+$button.x+$button.width/2)
    $y=[int]($box.Top+$button.y+$button.height/2)
    $limit=[Lexift.HistoryTests.Passive]::GetDoubleClickTime()
    [Lexift.Appearance.Desktop]::Click($app.Id,$Panel,$x,$y)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $next=(Wait-Controls $Panel @('app.toggle-theme'))['app.toggle-theme']
    $now=[Lexift.Appearance.Desktop]::Client($app.Id,$Panel)
    if ([Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $Panel -or !$next.enabled -or
        $x -le $now.Left+$next.x -or $x -ge $now.Left+$next.x+$next.width -or
        $y -le $now.Top+$next.y -or $y -ge $now.Top+$next.y+$next.height -or
        $timer.ElapsedMilliseconds+60 -ge $limit){throw 'double click target or timing changed'}
    [Lexift.Appearance.Desktop]::Click($app.Id,$Panel,$x,$y)
    $elapsed=$timer.ElapsedMilliseconds
    Write-Record 'checks.jsonl' @{test=$stage;interval_ms=$elapsed;system_limit_ms=$limit}
    if ($elapsed -ge $limit){throw 'double click interval exceeded'}
    [Threading.Thread]::Sleep(360)
    Save-Client $Panel "$tag-double"|Out-Null
}

function Test-CommandHistory {
    $database=Join-Path $directory 'recent.sqlite3'
    if ([IO.Path]::Exists($database)){throw 'pre-existing database'}
    Start-HistoryWindow 'background'
    $script:stage="$tag/cancel-search"
    $panel=Open-HotPanel
    if ([Lexift.Appearance.Desktop]::GetDpiForWindow($panel) -ne $requestedDpi){throw 'unexpected panel display'}
    [Lexift.Appearance.Desktop]::Unicode($app.Id,$panel,'LX_SYNTHETIC_Q_81C7 命令搜索样本')
    Wait-Absent $panel @('app.settings','app.guide')
    Send-Key $panel 27
    [void](Wait-Controls $panel @('app.settings','app.guide'))
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    $script:stage="$tag/first-success"
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'guide' 'app.guide'
    $settings=Wait-Window $settingsTitle
    [void](Wait-Controls $settings @('guide-key'))
    Invoke-Control $settings 'nav-privacy'
    Wait-Text $settings 'history-count' $(if($locale -eq 'zh'){'已记录 1 条命令'}else{'1 recorded command'})
    $databaseKey=[Lexift.Installation.Native]::Inspect($database,$false)
    if (!$databaseKey){throw 'successful command missing'}
    Assert-CommandState 'guide' -BeforeFault
    Test-RejectedCommand $settings
    if ($RetiredPreview){Test-RetiredCommand $settings}
    if ($WriterLock){Test-CommandContention $settings}
    $configWatch=$null
    $reader=Start-CommandSnapshot
    try {
        $script:stage="$tag/committed-command"
        $configWatch=[Lexift.HistoryTests.ConfigPublications]::new($directory)
        $panel=Open-HotPanel 32 $settings
        if($RapidCommands){Invoke-CommandDoubleClick $panel}
        else{Invoke-PanelCommand $panel 'toggle' 'app.toggle-theme'}
        $previousDark=($mode -eq 'dark') -xor $WriterLock.IsPresent
        Wait-TestValue $(if ($previousDark){'theme = "light"'}else{'theme = "dark"'})
        Send-Key $panel 27
        [void](Wait-Controls $panel @('app.settings','app.guide'))
        Send-Key $panel 27
        Assert-MainWindow $settings
        Wait-Text $settings 'history-count' $(if($locale -eq 'zh'){'已记录 2 条命令'}else{'2 recorded commands'})
        Assert-CommandState 'live'
        Write-Record 'checks.jsonl' @{test="$tag/committed-theme";publications=$configWatch.Count}
        if ($configWatch.Count -ne 1){throw 'theme did not commit exactly once'}
        if($reader.HasExited){throw 'reader exited before crash'}
        Stop-CommandAbruptly $settings
        $reader.StandardInput.WriteLine('interrupt')
        $reader.StandardInput.Close()
        if(!$reader.WaitForExit(4000) -or $reader.ExitCode -ne 0){throw 'snapshot verification failed'}
    }finally{
        if ($null -ne $configWatch){$configWatch.Dispose()}
        if(!$reader.HasExited){$reader.Kill();[void]$reader.WaitForExit(2500)}
        $reader.Dispose()
    }
    Assert-CommandState 'crash'
    Start-HistoryWindow 'background'
    $script:stage="$tag/reopen"
    $panel=Open-HotPanel
    $items=Wait-Controls $panel @('recent-app.guide','recent-app.toggle-theme')
    $newest=$items['recent-app.toggle-theme']
    $older=$items['recent-app.guide']
    if ($newest.y -gt $older.y -or ($newest.y -eq $older.y -and $newest.x -ge $older.x)){
        throw 'incorrect command order after restart'
    }
    Save-Client $panel "$tag-recovered"|Out-Null
    Assert-CommandState 'restart'
    Invoke-PanelCommand $panel 'settings' 'app.settings'
    $settings=Wait-Window $settingsTitle
    Invoke-Control $settings 'nav-privacy'
    Wait-Text $settings 'history-count' $(if($locale -eq 'zh'){'已记录 3 条命令'}else{'3 recorded commands'})
    Assert-CommandState 'settings'
    $script:stage="$tag/cancel-clear"
    $settingsHash=[Lexift.Installation.Native]::Hash($configuration)
    $confirm=if($locale -eq 'zh'){'清空记录'}else{'Clear history'}
    Invoke-Control $settings 'history-clear'
    Wait-Dialog $settings $confirm
    if (!(Wait-Controls $settings @('dialog-cancel'))['dialog-cancel'].focused){throw 'unsafe default focus'}
    Send-Key $settings 27
    Wait-Absent $settings @('dialog-cancel','dialog-ok')
    Assert-CommandState 'settings'
    $script:stage="$tag/confirmed-clear"
    Submit-Dialog $settings 'history-clear' $confirm
    Wait-Text $settings 'history-count' $(if($locale -eq 'zh'){'暂无记录'}else{'No recent commands'})
    Assert-CommandState 'empty'
    if ([Lexift.Installation.Native]::Hash($configuration) -cne $settingsHash){throw 'clear changed preferences'}
    [Lexift.Appearance.Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Stop-HistorySession
    Assert-CommandState 'quit'
    Write-Record 'checks.jsonl' @{test="$tag/completed";isolated=$true;wal_recovery=$true;ordered=$true;cancelled=$true;cleared=$true}
}

# A clock rollback is represented only by two future timestamps inside
# a newly created test database. Never set the host clock or edit a live file.
function Read-CommandOrder([string]$When,[string[]]$Commands) {
    $script:stage="$tag/order-$When"
    $panel=Open-HotPanel
    $ids=@($Commands|ForEach-Object {"recent-app.$_"})
    $tree=Wait-Controls $panel $ids
    $ordered=$true
    for ($i=1;$i -lt $ids.Count;$i++) {
        $earlier=$tree[$ids[$i-1]]
        $later=$tree[$ids[$i]]
        if ($earlier.y -gt $later.y -or ($earlier.y -eq $later.y -and $earlier.x -ge $later.x)) {
            $ordered=$false
        }
    }
    Save-Client $panel "$tag-clock-$When"|Out-Null
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    Assert-HistoryRoot
    if ([Lexift.Installation.Native]::Inspect($database,$false) -cne $databaseKey) {throw 'clock database changed'}
    $proof=python -I -B $inspector "order-$When" $identity|ConvertFrom-Json
    if ($LASTEXITCODE -or $proof.rows -ne $ids.Count -or !$proof.scanned -or $proof.diagnostics -ne 0) {
        throw 'clock database order mismatch'
    }
    Write-Record 'checks.jsonl' @{test=$stage;ordered=$ordered;rows=$proof.rows;sqlite=$true;scanned=$true}
    return $ordered
}

function Test-CommandClock {
    $script:stage="$tag/order-seed"
    Assert-HistoryRoot
    $database=Join-Path $directory 'recent.sqlite3'
    if ($kind -cne 'commands' -or $null -ne $app -or [IO.Path]::Exists($database)) {throw 'fresh command fixture required'}
    $data=python -I -B $inspector --order-seed
    if ($LASTEXITCODE -or $data.Length -gt 65536) {throw 'invalid seed'}
    $bytes=[Convert]::FromBase64String($data)
    Assert-HistoryRoot
    $file=[IO.File]::Open($database,'CreateNew','Write','None')
    try {
        $databaseKey=[Lexift.Installation.Native]::FileIdentity($file.SafeFileHandle)
        $file.Write($bytes)
    } finally {$file.Dispose()}
    if (!$databaseKey -or [Lexift.Installation.Native]::Inspect($database,$false) -cne $databaseKey) {throw 'unverified seed'}
    Start-HistoryWindow 'background'
    $initial=Read-CommandOrder 'initial' @('guide','settings')
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'toggle' 'app.toggle-theme'
    Wait-TestValue $(if($mode -eq 'dark'){'theme = "light"'}else{'theme = "dark"'})
    Send-Key $panel 27
    [void](Wait-Controls $panel @('app.settings','app.guide'))
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    $live=Read-CommandOrder 'live' @('guide','settings','toggle-theme')
    Stop-HistorySession
    Start-HistoryWindow 'background'
    # The panel keeps Quit last on an empty query to prevent accidental
    # activation. The independent stored order keeps its actual timestamp.
    $restart=Read-CommandOrder 'restart' @('guide','settings','toggle-theme','quit')
    Stop-HistorySession
    $script:stage="$tag/order-compare"
    if ($initial -isnot [bool] -or $live -isnot [bool] -or $restart -isnot [bool] -or !$initial -or !$live -or !$restart) {throw 'in-memory and stored recent order differ'}
}

#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.TrayTest

function Get-BrowserCommand {
    param([ValidateSet('history','pin','file')][string]$After='history')
    Confirm-OutputProfile
    $database=Join-Path $directory 'recent.sqlite3'
    if ([Native]::Inspect($probePath,$false) -cne $probeKey -or
        [Native]::Inspect($database,$false) -cne $databaseKey){
        throw 'command or fixture identity changed'
    }
    $record=python -I -B $dbProbe $identity $app.Id $After |ConvertFrom-Json
    if ($LASTEXITCODE -or !$record -or $record.counter -lt 1 -or $record.stamp -lt 1 -or
        $record.checksum -cnotmatch '^[0-9a-f]{64}$' -or
        [Native]::Inspect($database,$false) -cne $databaseKey){
        throw 'unexpected command state'
    }
    return $record
}

function Confirm-BlockedBrowser([bool]$Blocked,[string]$Route) {
    $script:stage="$tag/$scenario/$Route"
    Confirm-OutputProfile
    if (!$Blocked) {
        $history=Wait-Window $historyTitle
        Assert-ImportedRows $history 0
        [void](Wait-Preview 'images-close' $history -Enabled)
        Send-Key $history 27
        Wait-Window $historyTitle -Closed
        if (![Desktop]::Owned($app.Id,$editor)){throw 'browser took down editor'}
    } else {
        foreach ($step in 1..6) {
            [Threading.Thread]::Sleep(100)
            if ($app.HasExited -or [Desktop]::Find($app.Id,$historyTitle) -ne [IntPtr]::Zero -or
                ![Desktop]::Owned($app.Id,$dialog) -or [Desktop]::Find($app.Id,$saveTitle) -ne $dialog -or
                ![Desktop]::Owned($app.Id,$editor)){throw 'blocked operation changed windows'}
        }
    }
    Write-Record 'checks.jsonl' @{test="$stage/ui";blocked=$Blocked;editor=$true;preview=$Blocked;opened=!$Blocked}
}

function Invoke-BlockedTray([bool]$Blocked,[string]$Route) {
    . (Join-Path $PSScriptRoot '../tray/notification.ps1')
    . (Join-Path $PSScriptRoot '../tray/menu.ps1')
    function Write-Step([string]$Name,[hashtable]$Details) {
        Write-Record 'tray.jsonl' @{test="$tag/$scenario/$Route";action=$Name;checks=$Details}
    }
    $script:trayOpened=[IntPtr]::Zero
    $shortcut='Alt+Space'
    $hotkeyActive=$true
    $trayHost=[TrayProbe]::Host($app.Id)
    $existing=[TrayProbe]::Shell($true)
    $focused=[Desktop]::GetForegroundWindow()
    $ours=$focused -in $editor,$dialog -and [Desktop]::Owned($app.Id,$focused)
    Write-Record 'checks.jsonl' @{test="$tag/$scenario/$Route/preflight";running=!$app.HasExited
        notification_host=($trayHost -ne [IntPtr]::Zero);overflow=($existing -ne [IntPtr]::Zero)
        owned_foreground=$ours
        existing_browser=([Desktop]::Find($app.Id,$historyTitle) -ne [IntPtr]::Zero)}
    if ($app.HasExited -or $trayHost -eq [IntPtr]::Zero -or !$ours -or
        [Desktop]::Find($app.Id,$historyTitle) -ne [IntPtr]::Zero){throw 'unverified notification route'}
    try {
        # A visible overflow surface can coexist with the focused editor.
        # Use only the icon verified against our PID, GUID, UIA button and
        # hit point. Never close a flyout that predates this command.
        $popup=Open-Popup 'right'
        Assert-MenuOwner $popup
        Invoke-Control $popup 'tray-history.images'
        Wait-MenuClose $popup
        if ($app.HasExited -or [TrayProbe]::Host($app.Id) -ne $trayHost){throw 'tray owner changed'}
        Confirm-BlockedBrowser $Blocked $Route
    } finally {
        if ($script:trayOpened -ne $existing) { Close-TrayOverflow $script:trayOpened }
        $script:trayOpened=[IntPtr]::Zero
    }
}

function Invoke-BlockedPanel([IntPtr]$Owner,[bool]$Blocked,[string]$Route) {
    Confirm-OutputProfile
    if ([Desktop]::Find($app.Id,$historyTitle) -ne [IntPtr]::Zero){throw 'unexpected open history'}
    $panel=Open-HotPanel 32 $Owner
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::Alive($app.Id,$panel)) {
        if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 2400){throw 'panel not retired'}
        [Threading.Thread]::Sleep(22)
    }
    Confirm-BlockedBrowser $Blocked $Route
}

function Resume-ProofWindow([IntPtr]$Owner,[string]$Title,[string]$Id) {
    # A tray invocation may leave the notification area active. If so,
    # return to a verified, visible, non-destructive control with a real click.
    Confirm-OutputProfile
    if (![Desktop]::Owned($app.Id,$Owner)){throw 'missing proof window'}
    Wait-Window 'Lexift Next' -Closed
    if ([Desktop]::GetForegroundWindow() -ne $Owner) {
        $button=(Wait-Controls $Owner @($Id))[$Id]
        $bounds=[Desktop]::Client($app.Id,$Owner)
        if ($button.offscreen -or !$button.enabled){throw 'invalid reactivation point'}
        [Desktop]::Click($app.Id,$Owner,($bounds.Left+$button.x+$button.width/2),($bounds.Top+$button.y+$button.height/2))
    }
    if ((Wait-Window $Title) -ne $Owner){throw 'wrong owner after tray'}
}

function Test-BlockedHistory {
    $scenario='blocked-history'
    $historyTitle=if($zh){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $script:stage="$tag/$scenario/prepare"
    Confirm-OutputProfile
    $database=Join-Path $directory 'recent.sqlite3'
    $probePath=Join-Path $directory 'picture-history-probe'
    if ([IO.Path]::Exists($database) -or [IO.Path]::Exists((Join-Path $directory 'history-fixture'))){
        throw 'initial history not empty'
    }
    $probe=[IO.File]::Open($probePath,'CreateNew','Write','None')
    try {
        $probe.Write([Text.Encoding]::ASCII.GetBytes('publication'))
        $probe.Flush($true)
        $probeKey=[Native]::FileIdentity($probe.SafeFileHandle)
    } finally {$probe.Dispose()}
    if (!$probeKey){throw 'no marker identity'}
    # Establish one real success in the read-only browser before checking
    # rejected executions. This makes a duplicate timestamp update observable.
    Invoke-BlockedPanel $editor $false 'seed'
    [Threading.Thread]::Sleep(240)
    $databaseKey=[Native]::Inspect($database,$false)
    if (!$databaseKey){throw 'successful history command missing'}
    $prior=Get-BrowserCommand
    Open-Preview
    $failed=0
    foreach ($step in 'panel','tray','retry','tray-retry') {
        $blocked=$step -in 'panel','tray'
        $script:stage="$tag/$scenario/$step"
        switch ($step) {
            'panel' { Invoke-BlockedPanel $dialog $true $step }
            'tray' {
                Invoke-BlockedTray $true $step
                Resume-ProofWindow $dialog $saveTitle 'picture-save-name'
            }
            'retry' {
                Send-Key $dialog 27
                Wait-Editor
                Invoke-BlockedPanel $editor $false $step
            }
            'tray-retry' {
                Invoke-BlockedTray $false $step
                Resume-ProofWindow $editor $editorTitle 'picture-stage'
            }
        }
        [Threading.Thread]::Sleep(250)
        $current=Get-BrowserCommand
        $delta=[long]$current.counter-[long]$prior.counter
        $same=$current.checksum -ceq $prior.checksum
        $later=$current.stamp -gt $prior.stamp
        $correct=if ($blocked) {$delta -eq 0 -and $same -and !$later}
                 else {$delta -eq 1 -and !$same -and $later}
        Write-Record 'checks.jsonl' @{test="$tag/$scenario/$step/sqlite";blocked=$blocked;rows=1;file_changes=$delta
            timestamp_advanced=$later;unchanged=$same;verified=$correct;system_clipboard=$false}
        if (!$correct){++$failed}
        $prior=$current
    }
    $script:stage="$tag/$scenario/summary"
    if ($failed){throw 'busy command updated recent activity or retry wrote unexpectedly'}
    Assert-FixturePixels 'fixture' 'source'
}

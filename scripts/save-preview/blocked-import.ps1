#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.TrayTest

function Invoke-GuardedImportTray {
    param([ValidateSet('image.open','pin.image')][string]$Command)
    $attempt="$tag/$scenario/tray-$Command"
    . (Join-Path $PSScriptRoot '../tray/notification.ps1')
    . (Join-Path $PSScriptRoot '../tray/menu.ps1')
    function Write-Step([string]$Name,[hashtable]$Details) {
        Write-Record 'tray.jsonl' @{test=$attempt;action=$Name;checks=$Details}
    }
    Confirm-OutputProfile
    $script:trayOpened=[IntPtr]::Zero
    $shortcut='Alt+Space'
    $hotkeyActive=$true
    $trayHost=[TrayProbe]::Host($app.Id)
    $existing=[TrayProbe]::Shell($true)
    if ($trayHost -eq [IntPtr]::Zero -or ![Desktop]::Owned($app.Id,$dialog) -or
        [Desktop]::GetForegroundWindow() -ne $dialog) {throw 'preview not active before tray command'}
    try {
        $popup=Open-Popup 'right'
        Assert-MenuOwner $popup
        Invoke-Control $popup "tray-$Command"
        Wait-MenuClose $popup
        $script:stage=$attempt
        if ($app.HasExited -or [TrayProbe]::Host($app.Id) -ne $trayHost) {throw 'tray owner changed'}
        Confirm-ImportBusyNotice $zh
    } finally {
        if ($script:trayOpened -ne $existing) {Close-TrayOverflow $script:trayOpened}
        $script:trayOpened=[IntPtr]::Zero
    }
    Resume-ProofWindow $dialog $saveTitle 'picture-save-name'
    $script:stage=$attempt
}

function Assert-ImportCommit([string]$After,$Prior) {
    [Threading.Thread]::Sleep(240)
    $result=Get-BrowserCommand $After
    $delta=[long]$result.counter-[long]$Prior.counter
    $same=$result.checksum -ceq $Prior.checksum
    $later=$result.stamp -gt $Prior.stamp
    $valid=if ($After -eq 'history') {$delta -eq 0 -and $same -and !$later}
           else {$delta -eq 1 -and !$same -and $later}
    Write-Record 'checks.jsonl' @{test="$stage/sqlite";checkpoint=$After;file_changes=$delta;
        unchanged=$same;timestamp_advanced=$later;correct=$valid}
    if (!$valid) {throw 'unexpected recent command update'}
    return $result
}

function Test-BlockedImport {
    $scenario='blocked-import'
    $historyTitle=if ($zh) {'Lexift Next · 图片历史'} else {'Lexift Next · Image history'}
    $pinTitle=if ($zh) {'Lexift Next · 图片贴图'} else {'Lexift Next · Image pin'}
    $script:stage="$tag/$scenario/seed"
    Confirm-OutputProfile
    $database=Join-Path $directory 'recent.sqlite3'
    $probePath=Join-Path $directory 'picture-history-probe'
    foreach ($name in 'recent.sqlite3','history-fixture','picture-history-probe','history-half.png','copied.png') {
        if ([IO.Path]::Exists((Join-Path $directory $name))) {throw 'profile not empty'}
    }
    $probe=[IO.File]::Open($probePath,'CreateNew','Write','None')
    try {
        $probe.Write([Text.Encoding]::ASCII.GetBytes('publication'))
        $probe.Flush($true)
        $probeKey=[Native]::FileIdentity($probe.SafeFileHandle)
    } finally {$probe.Dispose()}
    if (!$probeKey) {throw 'no marker identity'}

    # Seed a real imported history entry and retire the editor first. An open
    # editor would independently reject imports and give a false positive.
    Send-Key $editor 67 17
    Assert-FixturePixels 'copied' 'source'
    Wait-Window 'Lexift Next' -Closed
    [void](Wait-PictureReady $editor '400 × 240 px')
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
    Set-TestFocus
    $browser=Open-ImportedHistory $source.Window
    Assert-ImportedRows $browser 1
    [void](Wait-Preview 'images-save' $browser -Enabled)
    $databaseKey=[Native]::Inspect($database,$false)
    if (!$databaseKey -or [Desktop]::Alive($app.Id,$editor)) {throw 'seed did not retire'}
    $prior=Get-BrowserCommand
    Invoke-Preview 'images-save' $browser
    $script:dialog=Wait-Window $saveTitle
    Set-PreviewInput 'picture-save-name' 'history-half.png'
    Set-PreviewInput 'picture-save-width' '200'
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    foreach ($route in 'panel','tray') {
        foreach ($action in 'image.open','pin.image') {
            $script:stage="$tag/$scenario/$route-$action"
            Confirm-OutputProfile
            if ($route -eq 'panel') {
                Invoke-ImportConflictPanel $dialog $zh $action
                Wait-Window 'Lexift Next' -Closed
            } else {
                Invoke-GuardedImportTray $action
            }
            if ((Wait-Window $saveTitle) -ne $dialog -or [Desktop]::Find($app.Id,$historyTitle) -ne $browser -or
                [Desktop]::Find($app.Id,$editorTitle) -ne [IntPtr]::Zero -or
                [Desktop]::Find($app.Id,$pinTitle) -ne [IntPtr]::Zero -or
                [IO.Path]::Exists((Join-Path $directory 'history-half.png'))) {throw 'import interrupted original workflow'}
            [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
            [void](Wait-Preview 'picture-save-submit' -Enabled)
            [void](Assert-ImportCommit 'history' $prior)
        }
    }

    $script:stage="$tag/$scenario/complete-original"
    Invoke-Preview 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    if ((Wait-Window $historyTitle) -ne $browser) {throw 'history not restored'}
    [void](Wait-Preview 'images-copy' $browser -Enabled)
    Assert-ImportedRows $browser 1 '200 × 120'
    Assert-OutputPng 'history_half'
    [void](Assert-ImportCommit 'history' $prior)

    # The same browser, now idle, must allow the clipboard pin. Closing it is
    # independent from the file retry and the previously exported file.
    $script:stage="$tag/$scenario/retry-pin"
    $panel=Open-HotPanel 32 $browser
    Invoke-PanelCommand $panel 'pin image' 'pin.image'
    $pin=Wait-ImagePin 400 240
    if ((Wait-Window $historyTitle) -ne $browser) {throw 'pin activated unexpectedly'}
    $prior=Assert-ImportCommit 'pin' $prior
    [Desktop]::Close($app.Id,$pin)
    Wait-Window $pinTitle -Closed
    Send-Key $browser 27
    Wait-Window $historyTitle -Closed

    $script:stage="$tag/$scenario/retry-file"
    Set-TestFocus
    $panel=Open-HotPanel 32 $source.Window
    Invoke-PanelCommand $panel 'dktp' 'image.open'
    $script:editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    [void](Assert-ImportCommit 'file' $prior)
    Assert-FixturePixels 'fixture' 'source'
    Assert-OutputPng 'history_half'
    Write-Record 'checks.jsonl' @{test="$tag/$scenario/summary";refused=4;retry=2;
        original_saved=$true;idle_browser_allowed=$true;system_clipboard=$false}
}

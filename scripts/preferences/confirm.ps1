function Wait-Dialog {
    param([IntPtr]$Window,[string]$Action)
    $tree = Wait-Controls $Window @('dialog-ok','dialog-cancel')
    if ($tree['dialog-ok'].name -cne $Action) { throw "incorrect confirmation for $Action" }
    if (-not $tree['dialog-cancel'].enabled -or -not $tree['dialog-ok'].enabled) { throw 'missing dialog choice' }
    [Threading.Thread]::Sleep(190)
}

function Submit-Dialog {
    param([IntPtr]$Window,[string]$Id,[string]$Action,[switch]$Cancel)
    Invoke-Control $Window $Id
    Wait-Dialog $Window $Action
    if ($Cancel) { Invoke-Control $Window dialog-cancel }
    else { Invoke-Control $Window dialog-ok }
    Wait-Absent $Window @('dialog-ok','dialog-cancel')
}

function Wait-Text {
    param([IntPtr]$Window,[string]$Id,[string]$Expected)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $tree = Wait-Controls $Window @($Id)
        if ($tree[$Id].name -ceq $Expected) { return }
        [Threading.Thread]::Sleep(30)
    } while ($timer.ElapsedMilliseconds -lt 2400)
    throw "unexpected status for $Id"
}

function Assert-History {
    param([string[]]$Ids=@())
    python -I -B (Join-Path $PSScriptRoot '../background/check-history.py') (Join-Path $directory 'recent.sqlite3') @Ids
    if ($LASTEXITCODE) { throw 'unexpected history' }
}

function Assert-MainWindow {
    param([IntPtr]$Window)
    Wait-Window 'Lexift Next' -Closed
    if ((Wait-Window $settingsTitle) -ne $Window) { throw 'expected the same settings window' }
}

function Test-ActualKey {
    param([IntPtr]$Window,[int]$Key)
    $panel = Open-HotPanel $Key $Window
    Send-Key $panel 27
    Assert-MainWindow $Window
}

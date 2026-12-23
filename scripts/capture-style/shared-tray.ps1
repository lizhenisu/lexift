using namespace Lexift.Appearance
using namespace Lexift.TrayTest

# The four labels include the origin, dimensions and local output minute.
# Compare the complete, ordered set across windows without logging the labels.
function Get-TrayHistoryDigest([hashtable]$Tree,[string[]]$Expected) {
    $ids=@($Tree.Keys|Where-Object {$_ -cmatch '^images-row-\d+$'}|Sort-Object {$Tree[$_].y})
    if (!$Expected.Count -or $ids.Count -ne $Expected.Count){throw 'unexpected image history count'}
    $last=-1
    $ordered=for ($i=0;$i -lt $ids.Count;++$i) {
        $id=$ids[$i]
        $row=$Tree[$id]
        $prefix=$Expected[$i]+' · '
        if ($row.offscreen -or !$row.enabled -or $row.width -lt 1 -or $row.height -lt 1 -or
            $row.y -lt $last -or $row.selected -ne ($i -eq 0) -or
            !$row.name.StartsWith($prefix,[StringComparison]::Ordinal) -or
            $row.name.Substring($prefix.Length) -cnotmatch '^\d{2}-\d{2}  \d{2}:\d{2}(?: UTC)?$'){
            throw 'unexpected image history row'
        }
        $last=$row.y+$row.height
        "$id=$($row.name)"
    }
    $bytes=[Text.Encoding]::UTF8.GetBytes(($ordered -join "`n"))
    return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
}

function Test-TrayHistoryChecks {
    $expected=@('Scrolling capture · 571 × 380','Screenshot · 450 × 380')
    $tree=@{}
    foreach ($i in 0,1) {
        $tree["images-row-$i"]=@{y=(100+80*$i);width=230;height=80;selected=($i -eq 0)
            enabled=$true;offscreen=$false;name=($expected[$i]+' · 12-01  17:35')}
    }
    $digest=Get-TrayHistoryDigest $tree $expected
    $tree['images-row-0'].name=$expected[0]+' · 12-01  17:36'
    if ($digest -ceq (Get-TrayHistoryDigest $tree $expected)){throw 'timestamp not checked'}
    foreach($property in 'offscreen','selected','y','name'){
        $row=$tree['images-row-1']
        $before=$row[$property]
        $row[$property]=switch ($property) {
            y {120}
            name {$expected[0]+' · 12-01  17:35'}
            default {$true}
        }
        try {[void](Get-TrayHistoryDigest $tree $expected)}
        catch {if ($_.Exception.Message -ceq 'unexpected image history row'){continue};throw}
        finally {$row[$property]=$before}
        throw 'invalid tray history accepted'
    }
}

function Read-TrayHistoryDigest([string[]]$Expected) {
    Assert-OcrProfile
    if ([IO.Path]::Exists((Join-Path $directory 'history-fixture')) -or
        [Desktop]::GetForegroundWindow() -ne $hw -or ![Desktop]::Owned($app.Id,$hw)){
        throw 'history source or active window changed'
    }
    Get-TrayHistoryDigest (Wait-Controls $hw @('images-preview','images-edit')) $Expected
}

function Open-SharedTray([string]$Title,[string]$Route) {
    # Use the same Explorer registration, UIA, ownership, foreground and hit
    # tests as the dedicated tray suite. Never capture Explorer or the menu.
    . (Join-Path $PSScriptRoot '../tray/menu.ps1')
    Assert-OcrProfile
    $locale=$Language
    $shortcut='Alt+Space'
    $hotkeyActive=$true
    $trayHost=[TrayProbe]::Host($app.Id)
    if ($app.HasExited -or !$desktopSource.Closed -or $trayHost -eq [IntPtr]::Zero -or
        [TrayProbe]::Shell($true) -ne [IntPtr]::Zero -or [Desktop]::Find($app.Id,$Title) -ne [IntPtr]::Zero){
        throw 'unverified tray or existing history'
    }
    Set-TestFocus
    $popup=Open-Popup 'right'
    $menuDpi=[Desktop]::GetDpiForWindow($popup)
    Assert-MenuOwner $popup
    $script:stage="$Route/select"
    Invoke-Control $popup 'tray-history.images'
    Wait-MenuClose $popup
    $script:hw=Wait-Window $Title
    if ($app.HasExited -or [TrayProbe]::Host($app.Id) -ne $trayHost -or
        [Desktop]::GetForegroundWindow() -ne $hw){throw 'history did not take focus'}
    Write-Record 'checks.jsonl' @{test="$Route/selection";action='tray-history.images';menu_dpi=$menuDpi
        input='right';native_dpi=[Desktop]::GetDpiForWindow($hw);menu_closed=$true;unseeded=$true}
}

function Place-SharedHistory {
    [Desktop]::Place($app.Id,$hw,$display,800,600)
    [Threading.Thread]::Sleep(180)
    [void](Wait-Style 'images-edit')
}

function Test-SharedTrayHistory([string[]]$Expected,[string]$Reference,[int]$Width,[int]$Height) {
    $afterRestart=$Expected.Count -eq 1
    $route=if ($afterRestart){"$scale-shared-tray-restart"}else{"$scale-shared-tray"}
    . (Join-Path $PSScriptRoot '../tray/notification.ps1')
    function Write-Step([string]$Name,[hashtable]$Details) {
        Write-Record 'tray.jsonl' @{test=$route;action=$Name;checks=$Details}
    }
    $script:trayOpened=[IntPtr]::Zero
    try {
        Confirm-TrayHistory $Expected $Reference $Width $Height
    } finally {
        # Closing the Explorer flyout can itself take the foreground. Do
        # that only after verifying focus, contents and the editor round trip.
        Close-TrayOverflow $script:trayOpened
        $script:trayOpened=[IntPtr]::Zero
    }
}

function Confirm-TrayHistory([string[]]$Expected,[string]$Reference,[int]$Width,[int]$Height) {
    $title=if($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $script:stage="$route/registered"
    Open-SharedTray $title $route
    $script:stage="$route/view"
    Place-SharedHistory
    $digest=Read-TrayHistoryDigest $Expected
    if (!$afterRestart -and $digest -cne $Reference){throw 'tray opened a different image history'}
    $client=[Desktop]::Client($app.Id,$hw)
    $area=(Wait-Style 'images-preview').bounds
    $pixels=Save-Client $hw $route
    $fit=Measure-HistoryPreview $pixels ($area.Left-$client.Left) ($area.Top-$client.Top) `
        $area.Width $area.Height $Width $Height $scale $mode
    Write-Record 'checks.jsonl' @{test="$route/fit";origins=$Expected.Count;source=@($Width,$Height)
        dpi=[Desktop]::GetDpiForWindow($hw);ordered=$digest;fit=$fit}
    $script:stage="$route/editor"
    Invoke-Control $hw 'images-edit'
    $opened=Wait-Window $editorTitle
    $state=Wait-Controls $opened @('picture-stage','picture-dimensions','picture-undo','picture-redo')
    if ($state['picture-dimensions'].name -cne "$Width × $Height px" -or
        $state['picture-undo'].enabled -or $state['picture-redo'].enabled){throw 'history editor source mismatch'}
    [Desktop]::Close($app.Id,$opened)
    Wait-Window $editorTitle -Closed
    if ((Wait-Window $title) -ne $hw){throw 'history changed on editor return'}
    [void](Wait-Style 'images-edit')
    if ((Read-TrayHistoryDigest $Expected) -cne $digest){throw 'opening an editor modified history'}
    Send-Key $hw 27
    Wait-Window $title -Closed
    Write-Record 'checks.jsonl' @{test=$route;reopened=$true;clean=$true;preserved=$true;restart=$afterRestart}
}

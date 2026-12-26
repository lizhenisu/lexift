# Additional K-only checks. The controller checks the console, VM identity,
# immutable optical manifest and absence of feature profiles before entry.
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation
using namespace Lexift.Coexist
using namespace System.Security.Cryptography

function Confirm-HistoryArchive([int]$Count) {
    if ($Count -notin 1,2 -or ![Native]::Inspect($historyFolder,$true) -or
        ![Native]::Inspect($archive,$false) -or (Get-Item -LiteralPath $archive).Length -gt 16384) {
        throw 'history envelope identity'
    }
    $file=[IO.File]::Open($archive,'Open','Read','Read')
    $clear=$null
    try {
        $bytes=[byte[]]::new($file.Length)
        $file.ReadExactly($bytes,0,$bytes.Length)
        $tagBytes=[Text.Encoding]::ASCII.GetBytes('LexiftNext:history'+[char]1)
        $prefix=$tagBytes.Length
        if ($bytes.Length -lt $prefix+8 -or
            [Convert]::ToHexString($bytes,0,$prefix) -cne [Convert]::ToHexString($tagBytes) -or
            [BitConverter]::ToUInt32($bytes,$prefix) -ne $bytes.Length-$prefix-4 -or
            [Text.Encoding]::ASCII.GetString($bytes).Contains('LXQ-')) {throw 'history envelope'}
        $cipher=[byte[]]$bytes[($prefix+4)..($bytes.Length-1)]
        $clear=[ProtectedData]::Unprotect($cipher,$tagBytes,[DataProtectionScope]::CurrentUser)
        if ($clear.Length -lt 7 -or [Text.Encoding]::ASCII.GetString($clear,0,5) -cne ('LXNH'+[char]1) -or
            [BitConverter]::ToUInt16($clear,5) -ne $Count) {throw 'history entries'}
        $offset=7
        foreach ($index in $Count..1) {
            $sample=if ($index -eq 1){1}else{5}
            $value=[Text.Encoding]::UTF8.GetBytes([GuestHistory]::Row($sample))
            if ($offset+12+$value.Length -gt $clear.Length -or [BitConverter]::ToUInt64($clear,$offset) -ne $index -or
                [BitConverter]::ToUInt32($clear,$offset+8) -ne $value.Length) {throw 'history entry length'}
            $offset+=12
            for ($j=0;$j -lt $value.Length;$j++) {
                if ($clear[$offset+$j] -ne $value[$j]) {throw 'history entry text'}
            }
            $offset+=$value.Length
        }
        if ($offset -ne $clear.Length) {throw 'extra history bytes'}
        return [Convert]::ToHexString([SHA256]::HashData($bytes))
    } finally {
        if ($null -ne $clear) {[Array]::Clear($clear,0,$clear.Length)}
        $file.Dispose()
    }
}

function Open-GuestHistory {
    Assert-File $exe $binary
    Set-TestFocus
    if (!$source.Matches($false) -or ![Source]::Free(1,32)) {throw 'startup selection'}
    $script:app=[Diagnostics.Process]::new()
    $start=$app.StartInfo
    $start.FileName=$exe
    $start.WorkingDirectory=$qadir
    $start.WindowStyle='Hidden'
    $start.CreateNoWindow=$true
    $start.UseShellExecute=$false
    foreach($param in '--en','--clipboard-history'){$start.ArgumentList.Add($param)}
    if(!$app.Start()){throw 'ordinary launch'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $clock.ElapsedMilliseconds -ge 7500) {throw 'no passive history'}
        $script:window=[Desktop]::Find($app.Id,$title)
        [Threading.Thread]::Sleep(30)
    } while (!$window)
    Wait-TestFocus
    $style=[Source]::GetWindowLongW($window,-20)
    if (($style -band 0x08000080) -ne 0x08000080 -or ($style -band 0x40000) -or
        $app.MainModule.FileName -ine $exe -or [Source]::Free(1,32)) {throw 'invalid history owner'}
}

function Test-HistoryState([int]$Count,[string]$State) {
    $wanted="Clipboard history · $State · $Count"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $map=Wait-HistoryTree @('clipboard-title')
        if ($map['clipboard-title'].name -ceq $wanted -and
            @($map.Keys|Where-Object {$_ -cmatch '^clipboard-paste-\d+$'}).Count -eq $Count) {
            for ($i=1;$i -le $Count;$i++) {
                $which=if ($i -eq 1){1}else{5}
                $expected=[GuestHistory]::Row($which).Replace([string][char]13,'')
                $button=$map["clipboard-paste-$i"]
                if (!$button -or !$button.visible -or !$button.name.EndsWith(" · $expected",[StringComparison]::Ordinal)) {
                    throw 'history row content'
                }
            }
            return
        }
        [Threading.Thread]::Sleep(50)
    } while ($timer.ElapsedMilliseconds -lt 4600)
    throw 'wrong history status'
}

function Test-GuestPasteRefusal([int]$Role) {
    $source.Choose($Role)
    if (!$source.Current() -or !$source.Matches($false)) {throw 'target state'}
    Click-History 'clipboard-paste-1'
    [void](Wait-HistoryTree @('clipboard-error','clipboard-dismiss') -Enabled @('clipboard-paste-1'))
    Wait-TestFocus
    if (!$source.Current() -or !$source.Matches($false)) {throw 'forbidden paste'}
    Click-History 'clipboard-dismiss'
    [void](Wait-HistoryTree @('clipboard-paste-1') @('clipboard-error'))
    Write-LabSignal 'paired' @{action='refusal';role=$Role;empty=$true;sequence=$true;keys=0;feedback=$true}
}

function Test-HistoryCollection {
    $script:stage='history-blank'
    Open-GuestHistory
    Test-HistoryState 0 'Off'
    [void](Wait-HistoryTree @('clipboard-enable','clipboard-settings'))
    Confirm-HistoryListener 0
    $source.Publish(0)
    [Threading.Thread]::Sleep(450)
    $source.Publish(1)
    [Threading.Thread]::Sleep(450)
    Test-HistoryState 0 'Off'
    if ([IO.Path]::Exists($archive) -or [IO.Path]::Exists($prefs)) {throw 'implicit collection'}
    Write-LabSignal 'paired' @{action='before-consent';listeners=0;rows=0;published=2;persisted=$false;passive=$true}
    Click-History 'clipboard-enable'
    $script:stage='history-consent'
    Test-HistoryState 1 'Recording'
    Wait-TestValue 'enabled = true'
    Confirm-HistoryListener 1
    $first=Confirm-HistoryArchive 1
    Write-LabSignal 'paired' @{action='enabled';listeners=1;rows=1;protected=$true;exact=$true;single_row=$true}
    foreach ($index in 2..4) {
        $script:stage="history-exclusion-$index"
        $source.Publish($index)
        [Threading.Thread]::Sleep(650)
        Test-HistoryState 1 'Recording'
        if (!$source.Current() -or (Confirm-HistoryArchive 1) -cne $first) {throw 'excluded data changed history'}
        Write-LabSignal 'paired' @{action='excluded';flag=$index;rows=1;unchanged=$true}
    }
    $script:stage='history-update'
    $source.Publish(5)
    Test-HistoryState 2 'Recording'
    $script:lastArchive=Confirm-HistoryArchive 2
    if ($lastArchive -ceq $first) {throw 'missing change'}
    Write-LabSignal 'paired' @{action='changed';rows=2;ordered=$true;exact=$true}
    Click-History 'clipboard-settings'
    $script:stage='history-pause'
    $settings=Wait-Window 'Lexift Next · Settings'
    [void](Wait-Controls $settings @('history-record') @('history-record'))
    Invoke-Control $settings 'history-record'
    Wait-TestValue 'enabled = false'
    Confirm-HistoryListener 0
    [Desktop]::Close($app.Id,$settings)
    Wait-Window 'Lexift Next · Settings' -Closed
    Set-TestFocus
    [Threading.Thread]::Sleep(250)
    $source.Publish(6)
    [Threading.Thread]::Sleep(850)
    if ((Confirm-HistoryArchive 2) -cne $lastArchive) {throw 'paused file changed'}
    Quit-FromPanel
    if (!$source.Current() -or (Confirm-HistoryArchive 2) -cne $lastArchive) {throw 'quit changed archive'}
    Write-LabSignal 'paired' @{action='paused';listeners=0;rows=2;unchanged=$true;exited=$true}
}

function Test-HistoryPaste {
    $script:stage='history-reopen'
    Open-GuestHistory
    Test-HistoryState 2 'Paused'
    Confirm-HistoryListener 0
    if (!$source.Current() -or (Confirm-HistoryArchive 2) -cne $lastArchive) {throw 'restart changed archive'}
    Write-LabSignal 'paired' @{action='reopened';listeners=0;rows=2;unchanged=$true;protected=$true}
    Test-GuestPasteRefusal 0
    Test-GuestPasteRefusal 1
    $source.Choose(2)
    if (!$source.Matches($false) -or !$source.Current()) {throw 'editor no longer blank'}
    Click-History 'clipboard-paste-1'
    $script:stage='history-paste'
    Wait-Window $title -Closed
    Wait-TestFocus
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while (!$source.Pasted()) {
        if ($timer.ElapsedMilliseconds -ge 2500) {throw 'paste failed'}
        [Threading.Thread]::Sleep(50)
    }
    [Threading.Thread]::Sleep(350)
    if (!$source.Pasted()) {throw 'duplicate paste'}
    Write-LabSignal 'paired' @{action='pasted';multiline=$true;exact=$true;focus=$true;keys=1;closed=$true}
    Quit-FromPanel
    if ((Confirm-HistoryArchive 2) -cne $lastArchive) {throw 'unexpected history write'}
    Write-LabSignal 'paired' @{action='retired';rows=2;unchanged=$true;exited=$true}
}

function Confirm-HistoryListener([int]$Expected) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $same=0
    while ($same -lt 3) {
        if ($source.Listeners($app) -eq $Expected) {++$same} else {$same=0}
        if ($timer.ElapsedMilliseconds -gt 4000) {throw 'notification lifecycle'}
        [Threading.Thread]::Sleep(70)
    }
}

function Test-GuestHistory {
    . (Join-Path $qadir 'scripts/history/controls.ps1')
    $profileRoot=Join-Path $local 'LexiftNext'
    $historyFolder=Join-Path $profileRoot 'history'
    $archive=Join-Path $historyFolder 'clipboard-history.dat'
    $configuration=$prefs=Join-Path $profileRoot 'clipboard.toml'
    $tag='history'
    $title='Lexift Next · Clipboard history'
    $passive=$true
    Test-HistoryCollection
    Test-HistoryPaste
}

using namespace Lexift.Appearance
using namespace Lexift.Installation

function Wait-HistoryProbe([string]$Name, [int]$Length) {
    if ($Name -notin 'history-probe.bin','history-probed'){throw 'invalid proof name'}
    $path=Join-Path $directory $Name
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 7000){throw 'probe not observed'}
        Wait-TestFocus
        Assert-HistoryRoot
        if ([IO.File]::Exists($path) -and [IO.FileInfo]::new($path).Length -eq $Length){
            return Read-HistoryEvidence $Name
        }
        [Threading.Thread]::Sleep(20)
    }while($true)
}

function Test-HistoryEditor([string]$Field) {
    $script:stage="$tag/prepare"
    Assert-HistoryRoot
    $source.Choose($Field)
    $hold=$Field -in 'changed','closed'
    $pin=$Field -eq 'writable' -and $requestedDpi -eq 120
    New-HistoryData 'history-target' $(if($hold){'editor-hold'}else{'editor'})
    $sample="  Morning light"+[char]13+[char]10+"早上好，世界。"+[char]13+[char]10+"아침 햇살  "
    foreach($name in 'history-probe.bin','history-probed','history-release','history-copy.sha256','history-paste.sha256'){
        if ([IO.Path]::Exists((Join-Path $directory $name))){throw 'prior evidence found'}
    }
    Start-HistoryWindow 'text'
    Click-History 'clipboard-enable'
    Wait-Count 12
    if ($pin){Click-History 'clipboard-pin'}
    $source.VerifyFocus()
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Click-History 'clipboard-paste-12'
    if ($hold) {
        $script:stage="$tag/first-identity"
        $ready=Wait-HistoryProbe 'history-probed' 1
        if ($ready -ne 1){throw 'invalid first proof'}
        $blocked=@('clipboard-paste-12','clipboard-copy-12','clipboard-delete-12','clipboard-paste-11')
        $tree=Wait-HistoryTree $blocked
        foreach($id in $blocked){if($tree[$id].enabled){throw 'conflicting action still enabled'}}
        Save-HistoryView 'pending'
        $source.VerifyFocus()
        if ($Field -ceq 'changed') {
            $source.SwitchFocus()
            New-HistoryData 'history-release' 'continue'
        } else {
            [Desktop]::Close($app.Id,$window)
            Wait-Window $title -Closed
        }
    }
    $script:stage="$tag/outcome"
    $bytes=Wait-HistoryProbe 'history-probe.bin' 5
    $elapsed=$timer.ElapsedMilliseconds
    $expected=switch($Field){
        writable {'3,3,1,1,1'}
        changed  {'1,1,0,0,2'}
        closed   {'1,1,0,0,3'}
        default  {'1,0,0,0,2'}
    }
    Write-Record 'checks.jsonl' @{test=$stage; attempts=$bytes[0];approved=$bytes[1];simulated_writes=$bytes[2]
        simulated_pastes=$bytes[3];outcome=$bytes[4];elapsed_ms=$elapsed;pinned=$pin}
    if (($bytes -join ',') -cne $expected){throw 'unexpected native provider decision'}
    if ($Field -ceq 'writable') {
        Assert-Transfer 'paste'
        if ($pin){
            Wait-Count 12
            [void](Wait-HistoryTree @('clipboard-paste-12') @('clipboard-error') @('clipboard-paste-12'))
        }else{Wait-Window $title -Closed}
    } elseif ($Field -cne 'closed') {
        [void](Wait-HistoryTree @('clipboard-error','clipboard-dismiss') -Enabled @('clipboard-paste-12'))
        Save-HistoryView 'blocked'
        Click-History 'clipboard-dismiss'
        [void](Wait-HistoryTree @('clipboard-paste-12') @('clipboard-error'))
    }
    Wait-TestFocus
    $source.VerifyFocus()
    if ([IO.Path]::Exists((Join-Path $directory 'history-copy.sha256')) -or
        ($Field -cne 'writable' -and [IO.Path]::Exists((Join-Path $directory 'history-paste.sha256')))){
        throw 'unapproved transfer'
    }
    Close-HistoryWindow
    Write-Record 'checks.jsonl' @{test="$tag/editor";native_focus=$true;empty_controls=$true;memory_only=$true}
}

using namespace Lexift.Appearance

. (Join-Path $PSScriptRoot 'host-trace.ps1')

# Include mouse placement and the normal 25 ms dispatch guard in the
# conservative upper bound. Neither the fixture nor the app polls the
# encoder more frequently than a normal recording.
function Invoke-TimedAction([IntPtr]$Bar,[string]$Action) {
    $item=Wait-RecordControl $Bar $Action
    $before=[Diagnostics.Stopwatch]::GetTimestamp()
    [Desktop]::Click($app.Id,$Bar,$item.xcenter,$item.ycenter)
    $after=[Diagnostics.Stopwatch]::GetTimestamp()
    return @($before,$after)
}

function Set-TimingOptions([IntPtr]$Bar,[int]$Index,[int]$Count) {
    $group=[int][Math]::Floor(4*($Index-1)/$Count)
    $fps=if($group -lt 2){30}else{60}
    $standard=$group%2 -eq 0
    Wait-RecordControl $Bar 'record-audio' '(无声|Silent)$'|Out-Null
    if($standard){
        Invoke-RecordControl $Bar 'record-video'
        Invoke-RecordControl $Bar 'record-standard'
        Wait-RecordControl $Bar 'record-start'|Out-Null
    }
    Invoke-RecordControl $Bar 'record-video'
    Invoke-RecordControl $Bar "record-$fps"
    Wait-RecordControl $Bar 'record-start'|Out-Null
    $sound=$Index%2 -eq 0
    if($sound){
        Invoke-RecordControl $Bar 'record-audio'
        Invoke-RecordControl $Bar 'record-system'
        Wait-RecordControl $Bar 'record-audio' '(系统声音|System audio)$'|Out-Null
    }
    return @{fps=$fps;standard=$standard;system_sound=$sound}
}

function Write-RecordTiming([int]$Index,$Selection,$Start,$Stop){
    $file=Join-Path $timingFolder "session-$Index.txt"
    $entry=Get-Item -LiteralPath $file -ErrorAction Stop
    if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint -or $entry.Length -gt 160){throw 'invalid timing evidence'}
    $line=[IO.File]::ReadAllText($file).Trim()
    if ($line -cnotmatch '^(\d+) (\d+) (30|60) ([01]) (\d+) (\d+)$' -or
        [int]$Matches[1] -ne $app.Id -or [int]$Matches[2] -ne $Index -or
        [int]$Matches[3] -ne $Selection.fps -or [int]$Matches[4] -eq [int]$Selection.standard){
        throw 'untagged or mismatched recording timing'
    }
    # The screenshot selection already owns timing.jsonl in this run.
    $measurement=@{
        round=$Index;dpi=$Dpi;fps=$Selection.fps;standard=$Selection.standard;system_sound=$Selection.system_sound
        qpc_frequency=[Diagnostics.Stopwatch]::Frequency;start_before=$Start[0];start_after=$Start[1]
        finish_before=$Stop[0];finish_after=$Stop[1];encoded_100ns=[long]$Matches[5];sealed_100ns=[long]$Matches[6]
    }
    # Older reference images emit just the original pair. Never infer a
    # missing stage from the reported duration or the media time origin.
    $detail=Join-Path $timingFolder "opening-$Index.txt"
    if (Test-Path -LiteralPath $detail) {
        $entry=Get-Item -LiteralPath $detail -Force -ErrorAction Stop
        if ($entry.PSIsContainer -or $entry.Attributes -band [IO.FileAttributes]::ReparsePoint -or
            $entry.Length -gt 256) {throw 'invalid opening evidence'}
        $line=[IO.File]::ReadAllText($detail).Trim()
        Add-OpeningCounters $line $app.Id $Index $measurement
    }
    Write-Record 'recording-timing.jsonl' $measurement
}

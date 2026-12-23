#Requires -Version 7.4
<#
.SYNOPSIS
    Reproduce the protected recording transitions in a controlled desktop session.
.DESCRIPTION
    Offline by default. The application must be an isolated recording-images
    Release copy under target/m14/bin with its preverified SHA256 file name.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$Sha256,
    [ValidateSet('Dense','Ink','Denial','Quit','Shape')][string]$Group='Dense',
    [ValidateRange(1,16)][int]$First=1,
    [ValidateRange(1,16)][int]$Count,
    [DateTimeOffset]$Before,
    [switch]$Desktop,
    [switch]$StopAtFailure
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$digest=$Sha256.ToUpperInvariant()
$test=Join-Path $root ('target/m14/bin/host-'+$digest.Substring(0,12)+'.exe')
$area=Join-Path $root 'target/m14'
$folder=Join-Path $area 'transitions'
$observer=Join-Path $PSScriptRoot 'host-output.py'
$driver=Join-Path $PSScriptRoot 'host.ps1'
$start=[DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ')
$evidence=Join-Path $folder $start
$exclusive=$PSBoundParameters.ContainsKey('Before')
$lowLoad=($Group -eq 'Dense')
function Confirm-Plain([string]$Location) {
    if (!(Test-Path -LiteralPath $Location) -or
        ([IO.File]::GetAttributes($Location) -band [IO.FileAttributes]::ReparsePoint)){
        throw 'missing or unsafe input'
    }
}
foreach($component in (Join-Path $root 'target'),$area,(Join-Path $area 'bin'),$test,$driver,$observer){
    Confirm-Plain $component
}
function Confirm-Snapshot {
    Confirm-Plain $test
    if ((Get-FileHash -LiteralPath $test).Hash -cne $digest) {throw 'test image mismatch'}
}
function Save-Receipt([string]$File,$Entry) {
    $line=$Entry|ConvertTo-Json -Compress -Depth 6
    [IO.File]::AppendAllText((Join-Path $evidence $File),$line+[Environment]::NewLine)
}
function Test-ExclusiveDesktop {
    $blocked=@(Get-Process -Name 'lexift-next*','测试 Lexift Next','host-*','freeze','wgc_probe',
        'desktop_probe','record_probe','occlusion_probe','probe-*','preview_clock*',
        'row_probe','receipts' -ErrorAction SilentlyContinue)
    if ($blocked.Count) {throw 'another application or native fixture is active'}
    $load=@{}
    foreach ($name in 'cargo','rustc','link','ffmpeg','ffprobe'){
        $load[$name]=@(Get-Process -Name $name -ErrorAction SilentlyContinue).Count
        if ($lowLoad -and $load[$name]) {throw 'dense transition measurement requires idle build and decoder tools'}
    }
    return $load
}
function Get-RecordingRows {
    # The six combinations exercise the same 60 Hz failure five times and
    # check the corresponding active 30 Hz exit with no synthetic audio.
    $quiet='-Dpi 96 -Language zh -Theme light -Accent lavender -FrameRate 30 -SceneProof -InputProbe -InkProbe Commit -Hotkeys -KeyboardProbe -SwitchProof'
    switch ($Group) {
        'Dense' {
            foreach ($i in 1..5) {
                '-Dpi 120 -Language en -Theme dark -Accent teal -FrameRate 60 -SceneProof -InputProbe -InkProbe Cancel -Hotkeys -KeyboardProbe -SwapHotkeys -Audio -FinishPaused -Standard -SwitchProof -RepeatDrawing'
            }
            "$quiet -RepeatDrawing"
        }
        'Ink' {
            # Same case order as the clean 16 R54 reference clips.
            '-Dpi 96 -Language zh -Theme light -Accent lavender -FrameRate 30 -SceneProof -InputProbe -InkProbe Commit -Hotkeys -KeyboardProbe -SwitchProof'
            '-Dpi 120 -Language en -Theme dark -Accent teal -FrameRate 60 -SceneProof -InputProbe -InkProbe Cancel -Hotkeys -KeyboardProbe -Audio -SyntheticInput Microphone -Standard -SwapHotkeys -FinishPaused -SwitchProof'
            '-Dpi 120 -Language en -Theme light -Accent rose -FrameRate 30 -SceneProof -InputProbe -InkProbe Cancel -Hotkeys -KeyboardProbe -Audio -Standard -SwitchProof'
            '-Dpi 96 -Language en -Theme dark -Accent teal -FrameRate 60 -SceneProof -InputProbe -InkProbe Commit -Hotkeys -KeyboardProbe -Audio -SyntheticInput System -Standard -SwapHotkeys -SwitchProof'
            '-Dpi 120 -Language zh -Theme dark -Accent lake -FrameRate 60 -SceneProof -InputProbe -InkProbe Cancel -Hotkeys -KeyboardProbe -Audio -SyntheticInput Microphone -SwapHotkeys -SwitchProof'
            '-Dpi 96 -Language en -Theme light -Accent amber -FrameRate 30 -SceneProof -InputProbe -InkProbe Commit -Hotkeys -KeyboardProbe -Standard -FinishPaused -SwitchProof'
            '-Dpi 120 -Language zh -Theme light -Accent graphite -FrameRate 30 -SceneProof -InputProbe -InkProbe Cancel -Hotkeys -KeyboardProbe -Audio -FinishPaused -SwitchProof'
            '-Dpi 96 -Language zh -Theme dark -Accent lavender -FrameRate 60 -SceneProof -InputProbe -InkProbe Commit -Hotkeys -KeyboardProbe -Audio -SyntheticInput System -SwapHotkeys -FinishPaused -SwitchProof'
            '-Dpi 96 -Language en -Theme light -Accent teal -FrameRate 60 -SceneProof -InputProbe -InkProbe Cancel -Hotkeys -KeyboardProbe -Audio -Standard -SwitchProof'
            '-Dpi 120 -Language zh -Theme light -Accent lake -FrameRate 60 -SceneProof -InputProbe -InkProbe Commit -Hotkeys -KeyboardProbe -Audio -SyntheticInput System -SwitchProof'
            '-Dpi 96 -Language zh -Theme dark -Accent amber -FrameRate 30 -SceneProof -InputProbe -InkProbe Cancel -Hotkeys -KeyboardProbe -Audio -SyntheticInput Microphone -SwapHotkeys -SwitchProof'
            '-Dpi 120 -Language en -Theme dark -Accent graphite -FrameRate 30 -SceneProof -InputProbe -InkProbe Commit -Hotkeys -KeyboardProbe -Standard -SwapHotkeys -SwitchProof'
            '-Dpi 96 -Language zh -Theme light -Accent lavender -FrameRate 60 -SceneProof -InputProbe -InkProbe Cancel -Hotkeys -KeyboardProbe -Audio -FinishPaused -SwitchProof'
            '-Dpi 120 -Language en -Theme light -Accent teal -FrameRate 60 -SceneProof -InputProbe -InkProbe Commit -Hotkeys -KeyboardProbe -Audio -SyntheticInput System -Standard -FinishPaused -SwitchProof'
            '-Dpi 96 -Language en -Theme dark -Accent lavender -FrameRate 30 -SceneProof -InputProbe -InkProbe Cancel -Hotkeys -KeyboardProbe -Audio -SyntheticInput Microphone -Standard -SwapHotkeys -FinishPaused -SwitchProof'
            '-Dpi 120 -Language zh -Theme dark -Accent rose -FrameRate 30 -SceneProof -InputProbe -InkProbe Commit -Hotkeys -KeyboardProbe -SwapHotkeys -FinishPaused -SwitchProof'
        }
        'Denial' {
            "$quiet -RejectSwitch -FinishPaused"
            '-Dpi 120 -Language en -Theme dark -Accent lake -FrameRate 60 -SceneProof -InputProbe -InkProbe Commit -Hotkeys -KeyboardProbe -SwapHotkeys -Audio -FinishPaused -SwitchProof -RejectSwitch'
        }
        'Quit' {
            '-Dpi 96 -Language zh -FrameRate 30 -Theme light -QuitDuring Recording'
            '-Dpi 120 -Language en -FrameRate 60 -Theme dark -QuitDuring Recording -Audio'
            '-Dpi 96 -Language en -FrameRate 60 -Theme light -QuitDuring Playing -Audio'
            '-Dpi 120 -Language zh -FrameRate 30 -Theme dark -QuitDuring Playing'
            '-Dpi 96 -Language zh -FrameRate 60 -Theme light -QuitDuring Export -Gif -Audio'
            '-Dpi 120 -Language en -FrameRate 30 -Theme dark -QuitDuring Export -Gif'
            '-Dpi 96 -Language en -FrameRate 60 -Theme dark -QuitDuring Export -CancelGif Encoding -CloseEncoding'
            '-Dpi 120 -Language zh -FrameRate 30 -Theme light -QuitDuring Export -CancelGif Encoding -CloseEncoding -Audio'
        }
        'Shape' {
            '-Dpi 96 -Language zh -FrameRate 30 -Theme light -Drawing -ShapedSelection'
            '-Dpi 120 -Language en -FrameRate 60 -Theme dark -Drawing -ShapedSelection -Audio -CancelWith Escape'
            '-Dpi 96 -Language en -FrameRate 60 -Theme dark -Drawing -ShapedSelection -CancelWith AltF4'
            '-Dpi 120 -Language zh -FrameRate 30 -Theme light -Drawing -ShapedSelection -Audio'
        }
    }
}
$rows=@(Get-RecordingRows)
if (!$PSBoundParameters.ContainsKey('Count')) {$Count=$rows.Count+1-$First}
if ($Count -lt 1 -or ($First+$Count-1) -gt $rows.Count){throw 'outside case table'}
Confirm-Snapshot
[void][IO.Directory]::CreateDirectory($folder)
Confirm-Plain $folder
if (Test-Path -LiteralPath $evidence){throw 'existing evidence'}
[void][IO.Directory]::CreateDirectory($evidence)
Confirm-Plain $evidence
Write-Output "Evidence target/m14/transitions/$start"
Save-Receipt 'session.json' @{sha256=$digest;group=$Group;first=$First;count=$Count;desktop=[bool]$Desktop}
$issues=0
$ran=0
for($n=$First;$n -lt $First+$Count;$n++){
    if ($exclusive -and [DateTimeOffset]::UtcNow -ge $Before) {break}
    $options=$rows[$n-1].Split(' ',[StringSplitOptions]::RemoveEmptyEntries)
    Confirm-Snapshot
    $beforeLoad=$null
    if ($Desktop){
        $beforeLoad=Test-ExclusiveDesktop
        $options+=@('-Desktop','-Binary',$test)
    }
    $utc=[DateTime]::UtcNow.ToString('o')
    # Run a fresh PowerShell process so C# interop types, cached UIA objects
    # and completed sessions cannot accidentally survive between trials.
    $output=@(& (Join-Path $PSHOME 'pwsh.exe') -NoProfile -NonInteractive -File $driver @options 2>&1)
    $code=$LASTEXITCODE
    $record=[ordered]@{case=$n;options=$rows[$n-1];start=$utc;load=$beforeLoad;host_exit=$code}
    if ($Desktop){
        $stamps=@($output|ForEach-Object {if($_ -cmatch '^Evidence target/m14/host/(\d{8}T\d{6}\.\d{7}Z)$'){$Matches[1]}})
        if ($stamps.Count -ne 1){throw "missing unique evidence for trial $n"}
        $stamp=$stamps[0]
        $record.run=$stamp
        $child=Join-Path $area "host/$stamp"
        Confirm-Plain $child
        $record.after=Test-ExclusiveDesktop
        $result=Get-Content (Join-Path $child 'result.json') -Raw|ConvertFrom-Json
        if (!$code) {
            $meta=Get-Content (Join-Path $child 'setup.json') -Raw|ConvertFrom-Json
            if ($meta.sha256 -cne $digest -or $meta.source -cne 'guarded synthetic rear HWND' -or
                $result.status -ne 'passed'){throw 'wrong host or source'}
            $log=Join-Path $child 'decode.log'
            if (Test-Path -LiteralPath $log) {throw 'prior decode'}
            python -B $observer $stamp *> $log
            $code=$LASTEXITCODE
            $record.verify_exit=$code
        } else {
            $record.stage=$result.stage
            $record.sites=$result.sites
        }
    }
    $record.end=[DateTime]::UtcNow.ToString('o')
    Save-Receipt 'cases.jsonl' $record
    ++$ran
    Write-Output "$Group $n of $($rows.Count) $(if($Desktop){$record.run}) host=$($record.host_exit) final=$code"
    if ($code){
        ++$issues
        if ($StopAtFailure -or !$Desktop) {break}
    }
}
Save-Receipt 'summary.json' @{ran=$ran;issues=$issues;remaining=$Count-$ran}
if ($issues -or $ran -ne $Count){exit 1}

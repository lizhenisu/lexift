#Requires -Version 7.4
using namespace Lexift.Appearance
# Synthetic video only. No test can supply a process ID, source asset or
# endpoint. Audible cases also require the explicit PlayPulses switch.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[A-F0-9]{64}$')][string]$Sha256,
    [ValidateSet('silent','mute','remove','half','original','clock','long')][string]$Case='silent',
    [ValidateSet(96,120)][int]$Dpi=96,
    [ValidateSet(30,60)][int]$Fps=60,
    [switch]$Desktop,
    [switch]$PlayPulses
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if(!$IsWindows -or ![Environment]::Is64BitProcess -or $Case -cne $Case.ToLowerInvariant() -or
    (($Case -ceq 'silent') -eq [bool]$PlayPulses) -or ($Case -ceq 'long' -and $Fps -ne 60)){
    throw 'Expected a 64-bit Windows process and a matching playback plan'
}
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$area=Join-Path $root 'target/m14'
$exe=Join-Path $area ("bin/meter-"+$Sha256.Substring(0,12)+'.exe')
function Confirm-PlaybackFile([string]$Name){
    $item=Get-Item -LiteralPath $Name -Force
    if ($item.LinkType -or $item.Attributes -band 1024){throw 'Unsafe playback input'}
}
foreach($entry in $root,(Join-Path $root 'target'),$area,(Join-Path $area 'bin'),$exe){
    Confirm-PlaybackFile $entry
}
if((Get-FileHash -LiteralPath $exe).Hash -cne $Sha256){throw 'Expected reviewed meter image'}
if(!$Desktop){ Write-Output 'Meter identity and arguments checked; no sound or desktop.'; return }
. (Join-Path $PSScriptRoot '../resident/load.ps1') -SkipUia
if(@(Get-Process -Name 'lexift-next*','meter-*','host-*','clock-*','lexift-r10-isolated','rustc','cargo' -ErrorAction SilentlyContinue).Count){
    throw 'Exclusive desktop required'
}
$time=[long][Lexift.Resident.Gesture]::LastInputTick()
$age=([Environment]::TickCount64-$time) -band 4294967295L
if ($age -lt 90000 -or $age -ge 2147483648 -or [Desktop]::GetForegroundWindow() -eq [IntPtr]::Zero){throw 'Active or unavailable desktop'}
$old=[Desktop]::UsePhysicalCoordinates()
try{
    $displays=@([Desktop]::Displays())
    $matching=@($displays | Where-Object Dpi -eq $Dpi)
    if($matching.Count -ne 1 -or $displays.Dpi -notcontains (216-$Dpi)){throw 'Required displays unavailable'}
    $bounds=$matching[0].Work
    if($bounds.Width -lt 960 -or $bounds.Height -lt 640){throw 'Workspace too small'}
    $x=$bounds.Left+[int][Math]::Floor(($bounds.Width-960)/2)
    $y=$bounds.Top+[int][Math]::Floor(($bounds.Height-640)/2)
}finally{[Desktop]::RestoreCoordinates($old)}
$parent=Join-Path $area 'playback'
[void][IO.Directory]::CreateDirectory($parent)
Confirm-PlaybackFile $parent
$id=[guid]::NewGuid().ToString('N')
$folder=Join-Path $parent $id
if(Test-Path -LiteralPath $folder){throw 'Reused playback folder'}
[void][IO.Directory]::CreateDirectory($folder)
Confirm-PlaybackFile $folder
Write-Output "Evidence target/m14/playback/$id"
$proc=[Diagnostics.Process]::new()
$handle=[IO.File]::Open($exe,'Open','Read','Read')
$launched=$false
$success=$false
$details=[ordered]@{run=$id;binary=$Sha256;mode=$Case;fps=$Fps;dpi=$Dpi;play_pulses=[bool]$PlayPulses;source='internal';observer='private window';loopback='own process only'}
try{
    if((Get-FileHash -InputStream $handle).Hash -cne $Sha256){throw 'Image changed'}
    $start=$proc.StartInfo
    $start.FileName=$exe
    $start.UseShellExecute=$false
    $start.CreateNoWindow=$true
    $start.WindowStyle='Hidden'
    $start.WorkingDirectory=$folder
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardError=$true
    $start.Environment['LEXIFT_PLAYBACK_SELF_ONLY']=$id
    [void]$start.Environment.Remove('LEXIFT_PLAYBACK_PULSE_CONSENT')
    if($PlayPulses){$start.Environment['LEXIFT_PLAYBACK_PULSE_CONSENT']="$id/$Case"}
    foreach($parameter in $id,$Case,$Fps,$Dpi,$x,$y){$start.ArgumentList.Add([string]$parameter)}
    if([Lexift.Resident.Gesture]::LastInputTick() -ne $time){throw 'Input changed'}
    $launched=$proc.Start()
    if(!$launched){throw 'Test launch failed'}
    $messages=$proc.StandardOutput.ReadToEndAsync()
    $diagnostic=$proc.StandardError.ReadToEndAsync()
    $limit=if($Case -ceq 'long'){900000}else{45000}
    if(!$proc.WaitForExit($limit)){throw 'Playback timeout'}
    $details.exit=$proc.ExitCode
    $log=$messages.GetAwaiter().GetResult()
    $errors=$diagnostic.GetAwaiter().GetResult()
    if($log.Length -gt 4MB -or $errors.Length -gt 2KB -or $log -cmatch '[^a-z0-9 .\r\n-]' -or
       $errors -cmatch '[^A-Za-z0-9 .\r\n-]'){throw 'Unexpected playback output'}
    $trace=Join-Path $folder 'timing.txt'
    if(Test-Path -LiteralPath $trace){throw 'Report exists'}
    [IO.File]::WriteAllText($trace,$log)
    $details.trace=(Get-FileHash -LiteralPath $trace).Hash
    $details.signals=@($errors -split '\r?\n'|Where-Object {$_})
    if($proc.ExitCode -or !$log.TrimEnd().EndsWith('retired')){throw 'Playback did not finish'}
    if([Lexift.Resident.Gesture]::LastInputTick() -ne $time){throw 'Other input during playback'}
    $movie=Join-Path $folder 'source.mp4'
    Confirm-PlaybackFile $movie
    $details.mp4=(Get-FileHash -LiteralPath $movie).Hash
    if(@(Get-ChildItem -LiteralPath (Join-Path $folder 'scratch') -Force).Count){throw 'Recording did not retire'}
    $success=$true
} finally {
    if($launched -and !$proc.HasExited){
        $proc.Kill()
        [void]$proc.WaitForExit(3500)
    }
    $proc.Dispose()
    $handle.Dispose()
    $details.completed=$success
    $dest=Join-Path $folder 'session.json'
    if(Test-Path -LiteralPath $dest){throw 'Report exists'}
    $details|ConvertTo-Json -Depth 6|Set-Content -LiteralPath $dest -Encoding utf8NoBOM
}

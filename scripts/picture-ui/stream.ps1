#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
[CmdletBinding()]
param(
    [string]$Binary='target/m12/live-sample-release.exe',
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [ValidateRange(1,10)][int]$Loops=10,
    [switch]$LifecycleOnly,
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs'),(Join-Path $PSScriptRoot '../appearance/Desktop.cs')
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$probe=[IO.Path]::GetFullPath($Binary,$root)
if (!$probe.StartsWith((Join-Path $root 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($probe) -ine '.exe'){throw 'probe under target required'}
$digest=[Native]::Hash($probe)
if($Check){Write-Host "Checked local sample executable $digest";return}
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$folder=Join-Path $root "target/m12/live-stream/$stamp"
if([Native]::Inspect($folder,$true)){throw 'duplicate evidence'}
New-Item -ItemType Directory -Path $folder|Out-Null
Write-Host "Evidence target/m12/live-stream/$stamp"
[IO.File]::WriteAllText((Join-Path $folder 'binary.sha256'),$digest)
$previous=[Desktop]::UsePhysicalCoordinates()
try {
    $displays=[Desktop]::Displays()
    $samples=@()
    foreach($scale in $Dpi) {
        $card=@($displays|Where-Object Dpi -eq $scale)
        if($card.Count -ne 1){throw 'controlled display unavailable'}
        $area=$card[0].Work
        $width=if($scale -eq 96){1900}else{1920}
        $height=if($scale -eq 96){1020}else{1080}
        if ($width -gt $area.Width -or $height -gt $area.Height){throw 'work area cannot fit controlled sample'}
        $left=$area.Left+[Math]::Floor(($area.Width-$width)/2)
        $top=$area.Top+[Math]::Floor(($area.Height-$height)/2)
        if ($LifecycleOnly) {
            $other=@($displays|Where-Object Dpi -ne $scale)
            if($other.Count -ne 1 -or $other[0].Work.Width -lt 950 -or $other[0].Work.Height -lt 650){
                throw 'second controlled display required'
            }
            $modes=@(2)
        } else { $modes=@(0,1) }
        foreach($covered in $modes) {
            if ([Native]::Hash($probe) -cne $digest){throw 'changed binary'}
            $child=[Diagnostics.Process]::new()
            $start=$child.StartInfo
            $start.FileName=$probe
            $start.WorkingDirectory=$folder
            $start.WindowStyle='Hidden'
            $start.UseShellExecute=$false
            $start.CreateNoWindow=$true
            $start.RedirectStandardOutput=$true
            $start.RedirectStandardError=$true
            $params=if ($LifecycleOnly) {
                '--lifetime',($area.Left+80),($area.Top+80),800,500,($other[0].Work.Left+80),($other[0].Work.Top+80)
            } else { '--measure',$left,$top,$width,$height,$Loops,$covered }
            foreach($arg in $params) {$start.ArgumentList.Add([string]$arg)}
            if(!$child.Start()){$child.Dispose();throw 'probe launch'}
            try {
                $out=$child.StandardOutput.ReadToEndAsync()
                $err=$child.StandardError.ReadToEndAsync()
                $timeout=if($LifecycleOnly){50000}else{$Loops*12500+6500}
                if(!$child.WaitForExit($timeout)){
                    $child.Kill($true)
                    [void]$child.WaitForExit(3000)
                    throw 'probe timeout'
                }
                if(!$out.Wait(1200) -or !$err.Wait(1200)){throw 'probe reply'}
                foreach($line in (($out.Result+$err.Result) -split '\r?\n'|Where-Object {$_})) {
                    if ($line -cmatch '^probe failed: [a-z ]{1,40}$') {
                        [IO.File]::AppendAllText((Join-Path $folder 'failure.log'),"$scale $covered $line"+[Environment]::NewLine)
                        throw 'acquisition failed'
                    }
                    if($LifecycleOnly){
                        if($line -cnotmatch '^dpi=(\d+) other=(\d+) open=(\d+) minimize=(\d+) restore=(\d+) outside=(\d+) resume=(\d+) move=(\d+) back=(\d+) end=(\d+)$'){
                            throw 'invalid lifecycle report'
                        }
                        if([int]$Matches[1] -ne $scale -or [int]$Matches[2] -ne $other[0].Dpi){throw 'unexpected DPI transition'}
                        $sample=[pscustomobject][ordered]@{
                            dpi=$scale;other=[int]$Matches[2];open_ms=[int]$Matches[3];minimize_ms=[int]$Matches[4]
                            restore_ms=[int]$Matches[5];outside_ms=[int]$Matches[6];resume_ms=[int]$Matches[7]
                            move_ms=[int]$Matches[8];back_ms=[int]$Matches[9];end_ms=[int]$Matches[10]
                        }
                        $samples+=$sample
                        [IO.File]::AppendAllText((Join-Path $folder 'lifetime.jsonl'),($sample | ConvertTo-Json -Compress)+[Environment]::NewLine)
                        Write-Host $line
                        continue
                    }
                    if($line -cnotmatch '^trial=(\d+) covered=(true|false) open_ms=(\d+) frames=(\d+) changed=(\d+) ms=(\d+) fps=(\d+\.\d+)$'){throw 'invalid probe reply'}
                    $sample=[pscustomobject][ordered]@{dpi=$scale;trial=[int]$Matches[1];covered=$Matches[2] -eq 'true';open_ms=[int]$Matches[3];frames=[int]$Matches[4];changed=[int]$Matches[5];ms=[int]$Matches[6];fps=[double]$Matches[7]}
                    if($sample.covered -ne [bool]$covered -or $sample.ms -lt 4500 -or $sample.changed -gt $sample.frames){throw 'inconsistent sample'}
                    $samples+=$sample
                    [IO.File]::AppendAllText((Join-Path $folder 'measurements.jsonl'),($sample|ConvertTo-Json -Compress)+[Environment]::NewLine)
                    Write-Host "$scale $line"
                }
                if ($child.ExitCode){throw 'probe exited unexpectedly'}
            } finally { $child.Dispose() }
        }
    }
    if($LifecycleOnly){
        if ($samples.Count -ne $Dpi.Count){throw 'incomplete lifecycle report'}
        [IO.File]::WriteAllText((Join-Path $folder 'result.json'),(@{verified=$samples.Count;measurement='source lifetime'}|ConvertTo-Json))
        return
    }
    if($samples.Count -ne 2*$Dpi.Count*$Loops -or @($samples|Where-Object fps -lt 27).Count){throw 'missing or slow frame delivery'}
    [IO.File]::WriteAllText((Join-Path $folder 'result.json'),(@{frames_verified=$samples.Count;minimum_fps=($samples|Measure-Object fps -Minimum).Minimum;measurement='worker delivery'}|ConvertTo-Json))
} finally {
    [Desktop]::RestoreCoordinates($previous)
}

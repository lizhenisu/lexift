#Requires -Version 7.4
[CmdletBinding()]
param(
    [ValidateSet('Smoke','Matrix','Long','Segments','Readiness','Presentation','Faults','Lifecycle','Soak','SoakTrim','Raw','Prepare')][string]$Mode='Smoke',
    [switch]$Desktop,
    [switch]$Dense,
    [switch]$Flip,
    [switch]$SkipBuild,
    [ValidatePattern('^[A-F0-9]{64}$')][string]$ObserverSha256,
    [ValidatePattern('^[A-F0-9]{64}$')][string]$ProbeSha256,
    [ValidateSet('baseline','low-power','output')][string]$Adapter
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$extended = $Mode -in 'Soak','SoakTrim'
$memoryRun = $Mode -eq 'Lifecycle' -or $extended
if ($extended) {
    if (!$SkipBuild -or !$ProbeSha256) {throw 'a digest-pinned allocation observer is required'}
    $Mode=if ($Mode -eq 'SoakTrim') {'SoakTrim'} else {'Soak'}
}
if ($Adapter -and $Mode -ne 'Prepare') {throw 'GPU selection is restricted to preparation'}
if ($Mode -eq 'Readiness') { $Mode='Readiness' }
if ($Mode -eq 'Presentation') { $Mode='Presentation' }
if ($Mode -eq 'Segments' -and !($Dense -and $Flip)) {throw 'segments requires the approved flip source'}
if($Dense -and $Mode -notin 'Smoke','Long','Segments','Raw'){throw 'use the moving field on the dedicated 1080p routes'}
if($Flip -or $Mode -eq 'Raw'){
    if(!$Dense -or !$SkipBuild -or !$ObserverSha256){throw 'use the dedicated observer and the moving field'}
    if(($Mode -eq 'Raw') -eq [bool]$ProbeSha256){throw 'raw uses the observer alone, encoded runs need the verified recording probe'}
}elseif($ObserverSha256){throw 'observer only used for raw reads or the flip source'}
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$exe=Join-Path $root 'target/platform-check/release/examples/record_probe.exe'
if ($Mode -eq 'Prepare') {
    $Mode='Prepare'
    $features='prepare-profile'
    if ($Adapter) {
        $Adapter=$Adapter.ToLowerInvariant()
        $features+=if ($Adapter -eq 'baseline'){',adapter-profile'}else{",adapter-$Adapter"}
    }
    $exe=Join-Path $root 'target/prepare-profile/release/examples/record_probe.exe'
}
function Get-VerifiedTool([ValidateSet('probe','watch')][string]$Kind,[string]$Sha){
    $digest=$Sha.ToUpperInvariant()
    $binary=Join-Path $root "target/m14/bin/$Kind-$($digest.Substring(0,12)).exe"
    $entry=Get-Item -LiteralPath $binary
    foreach ($node in $entry,$entry.Directory,$entry.Directory.Parent,$entry.Directory.Parent.Parent){
        if ($node.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'probe link'}
    }
    if ($entry.PSIsContainer -or (Get-FileHash -LiteralPath $binary).Hash -cne $digest){throw 'unexpected probe'}
    return $binary
}
if ($ObserverSha256){$observer=Get-VerifiedTool watch $ObserverSha256}
if ($Mode -eq 'Raw'){$exe=$observer}
if ($ProbeSha256) {
    if (-not $SkipBuild){throw 'a saved probe requires -SkipBuild'}
    $exe=Get-VerifiedTool probe $ProbeSha256
}
if (-not $SkipBuild) {
    Push-Location $root
    try {
        if ($Mode -eq 'Prepare') {
            cargo build --locked --offline --release -j 1 -p lexift-recorder --features $features --example record_probe --target-dir target/prepare-profile
        } else {
            cargo build --locked --release -j 2 -p lexift-recorder --features native-tests --example record_probe --target-dir target/platform-check
        }
        if ($LASTEXITCODE -ne 0) {throw 'record probe build failed'}
    } finally {Pop-Location}
}
if (-not $Desktop) {return}
if ($Mode -eq 'Prepare') {
    # Only our offline deployment or the existing digest-pinned probe. No
    # parameter can select a live monitor backend, flip source or recording.
    $file=[IO.FileInfo]::new($exe)
    if (!$file.Exists) {throw 'missing preparation probe'}
    foreach ($part in $file,$file.Directory,$file.Directory.Parent,$file.Directory.Parent.Parent,
        [IO.DirectoryInfo]::new((Join-Path $root 'target'))) {
        if (!$part.Exists -or ($part.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'linked preparation probe'
        }
    }
    if ($file.Length -le 0 -or $file.Length -gt 128MB) {throw 'unexpected preparation image'}
    $image=[Text.Encoding]::UTF8.GetString([IO.File]::ReadAllBytes($exe))
    foreach ($marker in '--recording-prepare-only','prepared 24 released 24') {
        if (!$image.Contains($marker)) {throw 'missing isolated preparation feature'}
    }
    foreach ($candidate in 'baseline','low-power','output') {
        if ($image.Contains("r10-gpu-$candidate") -ne ($candidate -ceq $Adapter)) {
            throw 'wrong preparation GPU build'
        }
    }
    $image=$null
    $profileHash=(Get-FileHash -LiteralPath $exe).Hash
    $target=[IO.DirectoryInfo]::new((Join-Path $root 'target/m14'))
    if (!$target.Exists) {$target.Create();$target.Refresh()}
    if ($target.Attributes -band [IO.FileAttributes]::ReparsePoint) {throw 'linked run root'}
}
function New-FixtureProcess([string]$Binary,[string[]]$Arguments) {
    $child=[Diagnostics.Process]::new()
    $start=$child.StartInfo
    $start.FileName=$Binary
    $start.WorkingDirectory=$root
    $start.UseShellExecute=$false
    $start.WindowStyle='Hidden'
    $start.CreateNoWindow=$true
    $start.RedirectStandardInput=$true
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardError=$true
    $start.Environment['LEXIFT_RECORDING_FIXTURE']='controlled'
    foreach($item in $Arguments){$start.ArgumentList.Add($item)}
    if (-not $child.Start()) {$child.Dispose();throw 'fixture process launch failed'}
    return $child
}
$stamp=[DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ')
$folder=Join-Path $root "target/m14/$stamp"
if ($Mode -eq 'Prepare' -or $extended) {
    [void](New-Item -ItemType Directory -Path $folder -ErrorAction Stop)
    if (([IO.DirectoryInfo]$folder).Attributes -band [IO.FileAttributes]::ReparsePoint) {throw 'linked evidence'}
} else {[void][IO.Directory]::CreateDirectory($folder)}
$log=Join-Path $folder 'native.log'
[IO.File]::WriteAllText((Join-Path $folder 'probe.sha256'),(Get-FileHash $exe -Algorithm SHA256).Hash)
$sourceFile=if($Flip){$observer}else{Join-Path $PSScriptRoot 'Surface.cs'}
[IO.File]::WriteAllText((Join-Path $folder 'source.sha256'),(Get-FileHash -LiteralPath $sourceFile -Algorithm SHA256).Hash)
if($Flip){[IO.File]::WriteAllText((Join-Path $folder 'flip.txt'),'v1')}
Write-Host "record-$stamp"
function Write-RecordLine([string]$Line) {
    if ($Mode -eq 'Raw' -and $Line -cmatch '^raw [0-9]{1,19} [0-9]{1,6} [0-9A-F]{600}$'){
        [IO.File]::AppendAllText($log,$Line+[Environment]::NewLine)
        return
    }
    if ($Line -cnotmatch '^[A-Za-z0-9 ._=-]{1,200}$'){throw 'invalid record output'}
    [IO.File]::AppendAllText($log,$Line+[Environment]::NewLine)
    Write-Host $Line
}
if ($Adapter) {Write-RecordLine "mode $Mode $Adapter"} else {Write-RecordLine "mode $Mode"}
if ($memoryRun) {Add-Type -Path (Join-Path $PSScriptRoot '../lifecycle/Counters.cs')}
$arguments=@('-NoProfile','-File',(Join-Path $PSScriptRoot 'source.ps1'))
if($Dense){
    $arguments+='-Dense'
    [IO.File]::WriteAllText((Join-Path $folder 'dense.txt'),'v1')
}
$source=if ($Flip){New-FixtureProcess $observer @('--cards')}
    else{New-FixtureProcess (Get-Command pwsh).Source $arguments}
try {
    $header=$source.StandardOutput.ReadLineAsync()
    if (-not $header.Wait(7000) -or $header.Result -notmatch '^ready (\d+) (\d+)$') {throw 'source failed'}
    if ($Mode -eq 'Prepare' -and ($source.HasExited -or (Get-FileHash -LiteralPath $exe).Hash -cne $profileHash -or
        (Get-FileHash -LiteralPath $sourceFile).Hash -cne [IO.File]::ReadAllText((Join-Path $folder 'source.sha256')))) {
        throw 'preparation input changed'
    }
    $probe=New-FixtureProcess $exe @($stamp,$Mode,$source.Id,$Matches[1],$Matches[2])
    $query=$null
    $elapsed=[Diagnostics.Stopwatch]::StartNew()
    try {
        if ($memoryRun) {
            $query=[Lexift.Lifecycle.GpuCounters]::new()
        } else {$probe.StandardInput.Close()}
        $last=''
        while ($true) {
            $read=$probe.StandardOutput.ReadLineAsync()
            if (-not $read.Wait(48000)) {throw 'test worker unresponsive'}
            if ($null -eq $read.Result) {break}
            $last=$read.Result
            Write-RecordLine $last
            if ($memoryRun -and $last -cmatch '^retired (\d+) (cancel|seal|idle|baseline|shutdown)$') {
                $round=[int]$Matches[1]
                $kind=$Matches[2]
                $probe.Refresh()
                $gpu=$query.Read($probe.Id)
                $native=[Lexift.Lifecycle.Desktop]::Count($probe.Id)
                $sample=[ordered]@{
                    round=$round
                    phase=$kind
                    threads=$probe.Threads.Count
                    handles=$probe.HandleCount
                    private_bytes=$probe.PrivateMemorySize64
                    working_set_bytes=$probe.WorkingSet64
                    gdi=[Lexift.Lifecycle.Desktop]::Objects($probe,0)
                    user=[Lexift.Lifecycle.Desktop]::Objects($probe,1)
                    windows=$native.Total
                    visible=$native.Visible
                    gpu_instances=$gpu.MemoryInstances
                    gpu_committed_bytes=$gpu.CommittedBytes
                    gpu_dedicated_bytes=$gpu.DedicatedBytes
                    gpu_shared_bytes=$gpu.SharedBytes
                }
                if ($extended){
                    $sample['wall_ms']=$elapsed.ElapsedMilliseconds
                    $sample['cpu_ticks']=$probe.TotalProcessorTime.Ticks
                }
                [IO.File]::AppendAllText((Join-Path $folder 'lifetime.jsonl'),($sample | ConvertTo-Json -Compress)+[Environment]::NewLine)
                $probe.StandardInput.WriteLine('ok')
            }
        }
        if (-not $probe.WaitForExit(5000)) {throw 'test worker did not retire'}
        $err=$probe.StandardError.ReadToEnd().Trim()
        if ($err) {Write-RecordLine $err}
        if ($probe.ExitCode -ne 0 -or $last -ne 'passed release') {throw 'native recording failed'}
    } finally {
        if ($null -ne $query) {$query.Dispose()}
        if (-not $probe.HasExited) {$probe.Kill();[void]$probe.WaitForExit(2500)}
        $probe.Dispose()
    }
} catch {
    Write-RecordLine 'failed driver'
    throw
} finally {
    try {
        if (-not $source.HasExited) {
            $source.StandardInput.WriteLine('quit')
            $source.StandardInput.Close()
            if (-not $source.WaitForExit(3000)) {
                $source.Kill();[void]$source.WaitForExit(2500)
                throw 'source did not retire'
            }
        }
        if ($source.ExitCode -ne 0){throw 'source failure'}
    } finally {$source.Dispose()}
}

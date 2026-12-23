#Requires -Version 7.4
# Repeated CPU-only measurements of an already built, isolated picture fixture.
# Keep this independent of the desktop tests and of Cargo.
using namespace Lexift.Installation
[CmdletBinding()]
param(
    [ValidateRange(1,25)][int]$Loops=5,
    [ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$Sha256,
    [ValidatePattern('^picture-fixtures-[a-z0-9-]{1,32}[.]exe$')][string]$Sample='picture-fixtures-release.exe',
    [switch]$StressHalf,
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$binary=Join-Path $root "target/m12/$Sample"
$digest=[Native]::Hash($binary)
if ($Check){Write-Host "Prebuilt CPU fixture $digest";return}
if (!$Sha256 -or $digest -ine $Sha256){throw 'expected fixture digest required'}
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$folder=Join-Path $root "target/m12/cpu/$stamp"
if([Native]::Inspect($folder,$true)){throw 'evidence collision'}
New-Item -ItemType Directory -Path $folder|Out-Null
[IO.File]::WriteAllText((Join-Path $folder 'binary.sha256'),$digest)
Write-Host "Evidence target/m12/cpu/$stamp"
$proof=Join-Path $folder 'samples.jsonl'
$size='preflight'
$count=0
try {
    foreach ($size in '1000x1000','4000x2000','5000x4000','8000x5000','600x16000','600x32768'){
        $width,$height=$size.Split('x')
        for ($trial=1;$trial -le $Loops;$trial++){
            if ([Native]::Hash($binary) -ine $digest){throw 'fixture changed'}
            $start=[Diagnostics.ProcessStartInfo]::new($binary)
            $start.WindowStyle='Hidden'
            $start.WorkingDirectory=$folder
            $start.UseShellExecute=$false
            $start.CreateNoWindow=$true
            $start.RedirectStandardInput=$true
            $start.RedirectStandardOutput=$true
            $start.RedirectStandardError=$true
            foreach($value in '--bench',$width,$height){$start.ArgumentList.Add($value)}
            $worker=[Diagnostics.Process]::Start($start)
            try {
                $errorStream=$worker.StandardError.ReadToEndAsync()
                $ready=$worker.StandardOutput.ReadLineAsync()
                if(!$ready.Wait(25000) -or $ready.Result -cne 'frame-ready'){throw 'missing frame checkpoint'}
                $worker.Refresh()
                $private=$worker.PrivateMemorySize64
                $working=$worker.PeakWorkingSet64
                $line=$worker.StandardOutput.ReadLineAsync()
                $worker.StandardInput.WriteLine('continue')
                $worker.StandardInput.Close()
                $clock=[Diagnostics.Stopwatch]::StartNew()
                while (!$worker.WaitForExit(5)) {
                    if($clock.ElapsedMilliseconds -gt 25000){throw 'fixture timeout'}
                    $worker.Refresh()
                    if ($worker.HasExited){break}
                    $private=[Math]::Max($private,$worker.PrivateMemorySize64)
                    $working=[Math]::Max($working,$worker.PeakWorkingSet64)
                }
                if($worker.ExitCode -or !$line.Wait(1600) -or !$errorStream.Wait(1600) -or $errorStream.Result.Length -ne 0){throw 'fixture output'}
                if ($line.Result -cnotmatch '^size=(\d+x\d+) init_us=(\d+) full_us=(\d+) browse5_us=(\d+) half_us=(\d+|budget-refused) cancel_preflight_us=(\d+) cache_bytes=(\d+) released=true$'){throw 'invalid measurement'}
                if($Matches[1] -cne $size -or [int]$Matches[7] -gt 32MB){throw 'incorrect allocation'}
                $measurement=[ordered]@{size=$size;trial=$trial;create_us=[int64]$Matches[2];full_us=[int64]$Matches[3];browse5_us=[int64]$Matches[4];half_us=$Matches[5];preflight_us=[int64]$Matches[6];cache_bytes=[int64]$Matches[7];released=$true;private_sample=$private;peak_working=$working}
                [IO.File]::AppendAllText($proof,($measurement|ConvertTo-Json -Compress)+[Environment]::NewLine)
                ++$count
            } finally {
                if(!$worker.HasExited){$worker.Kill();[void]$worker.WaitForExit(2000)}
                $worker.Dispose()
            }
        }
        Write-Host "$size verified $Loops times"
    }
    if($StressHalf) {
        $size='8000x5000-kernel'
        for ($trial=1;$trial -le $Loops;$trial++) {
            if ([Native]::Hash($binary) -ine $digest) {throw 'fixture changed'}
            $start=[Diagnostics.ProcessStartInfo]::new($binary)
            $start.WindowStyle='Hidden'
            $start.WorkingDirectory=$folder
            $start.UseShellExecute=$false
            $start.CreateNoWindow=$true
            $start.RedirectStandardOutput=$true
            $start.RedirectStandardError=$true
            $start.ArgumentList.Add('--stress-half')
            $worker=[Diagnostics.Process]::Start($start)
            try {
                $out=$worker.StandardOutput.ReadToEndAsync()
                $err=$worker.StandardError.ReadToEndAsync()
                if(!$worker.WaitForExit(12000) -or $worker.ExitCode -or !$err.Wait(1400) -or !$out.Wait(1400) -or $err.Result.Length){throw 'kernel stress timeout'}
                if($out.Result.Trim() -cnotmatch '^stress_half_us=(\d+) pixels=10000000 verified=true$'){throw 'kernel sample mismatch'}
                $row=[ordered]@{trial=$trial;size=$size;kernel_us=[int64]$Matches[1];verified=10000000}
                [IO.File]::AppendAllText((Join-Path $folder 'kernel.jsonl'),($row|ConvertTo-Json -Compress)+[Environment]::NewLine)
            } finally {
                if(!$worker.HasExited){$worker.Kill();[void]$worker.WaitForExit(2000)}
                $worker.Dispose()
            }
        }
    }
    [IO.File]::WriteAllText((Join-Path $folder 'result.json'),(@{status='passed';samples=$count;frontend=$false;independent_kernel=[bool]$StressHalf}|ConvertTo-Json))
} catch {
    [IO.File]::WriteAllText((Join-Path $folder 'result.json'),(@{status='failed';samples=$count;size=$size;line=$_.InvocationInfo.ScriptLineNumber}|ConvertTo-Json))
    throw "CPU measurement failed at $size"
}

#Requires -Version 7.4
<#
.SYNOPSIS
    Measure native and compatible local translation using a reviewed offline model.
.DESCRIPTION
    Disposable loopback server only. Never start, replace or stop a personal
    Ollama service. All generated data remains under this worktree's target.
    Experiment adds two fixed prompts, held-out multiline inputs and two
    independent automatic-source passes using freshly discovered defaults.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ModelDirectory,
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$Sha256,
    [switch]$Experiment,
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if (!$IsWindows -or [IntPtr]::Size -ne 8){throw 'x64 Windows required'}
$repo=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$target=Join-Path $repo 'target/'
$model=[IO.Path]::GetFullPath($ModelDirectory,$repo)
$test=[IO.Path]::GetFullPath($Binary,$repo)
$ollama=(Get-Command ollama.exe -CommandType Application|Select-Object -First 1).Source
$signature=Get-AuthenticodeSignature -LiteralPath $ollama
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '^CN=Ollama Inc\.,') {
    throw 'review the local server publisher'
}

function Assert-OwnedPath([string]$Name) {
    if (!$Name.StartsWith($target,[StringComparison]::OrdinalIgnoreCase)){throw 'use isolated target assets'}
    $part=$Name
    while ($part -ine $repo) {
        $item=Get-Item -LiteralPath $part -Force
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint -or $item.LinkType) {throw 'linked input refused'}
        $part=[IO.Path]::GetDirectoryName($part.TrimEnd([char]92,[char]47))
    }
}
Assert-OwnedPath $test
if ([IO.Path]::GetFileName($test) -cnotmatch '^local_model-[a-f0-9]{16}\.exe$' -or
    (Get-FileHash -LiteralPath $test).Hash -ine $Sha256){throw 'unexpected test program'}
Assert-OwnedPath $model
$manifest=Join-Path $model 'manifests/registry.ollama.ai/library/qwen2.5/1.5b'
Assert-OwnedPath $manifest
$pin='65EC06548149B04C096A120E4A6DA9D4017EA809C91734EA5631E89F96DDC57B'
if((Get-FileHash -LiteralPath $manifest).Hash -cne $pin){throw 'model package identity'}
$spec=Get-Content $manifest -Raw|ConvertFrom-Json
$allowed=@($manifest)
foreach($payload in (@($spec.config)+$spec.layers)){
    if($payload.digest -cnotmatch '^sha256:([a-f0-9]{64})$'){throw 'model digest'}
    $digest=$Matches[1]
    $file=Join-Path $model "blobs/sha256-$digest"
    Assert-OwnedPath $file
    if((Get-Item -LiteralPath $file).Length -ne $payload.size -or (Get-FileHash -LiteralPath $file).Hash -ine $digest){
        throw 'model layer check'
    }
    $allowed+=$file
}
foreach($entry in Get-ChildItem -LiteralPath $model -Force -Recurse){
    Assert-OwnedPath $entry.FullName
    if(!$entry.PSIsContainer -and $entry.FullName -notin $allowed){throw 'unexpected model inputs'}
}
if($Check){Write-Output 'Model, local server publisher and test program verified';return}

$run=[guid]::NewGuid().ToString('N')
$out=Join-Path $target "m8/model-review/$run"
if(Test-Path $out){throw 'existing session'}
$homeDir=Join-Path $out 'sandbox'
foreach($name in '.ollama','Local','Roaming','Temp','Cache'){
    $fresh=Join-Path $homeDir $name
    [void][IO.Directory]::CreateDirectory($fresh)
    Assert-OwnedPath $fresh
}
Write-Host "Evidence target/m8/model-review/$run"
$local=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
try{$local.Start();$port=$local.LocalEndpoint.Port}finally{$local.Stop()}
$origin="http://127.0.0.1:$port"
$process=[Diagnostics.Process]::new()
$info=$process.StartInfo
$info.FileName=$ollama
$info.WorkingDirectory=$homeDir
$info.ArgumentList.Add('serve')
$info.UseShellExecute=$false
$info.RedirectStandardError=$true
$info.RedirectStandardOutput=$true
$info.RedirectStandardInput=$true
$info.CreateNoWindow=$true
$info.WindowStyle='Hidden'
$info.Environment.Clear()
foreach($key in 'WINDIR','SystemRoot','SystemDrive','ProgramFiles','ProgramData','PROCESSOR_ARCHITECTURE','NUMBER_OF_PROCESSORS'){
    $value=[Environment]::GetEnvironmentVariable($key)
    if($value){$info.Environment[$key]=$value}
}
$isolated=@{
    PATH=([IO.Path]::GetDirectoryName($ollama)+';'+[Environment]::SystemDirectory+';'+$env:SystemRoot)
    HOME=$homeDir;USERPROFILE=$homeDir;LOCALAPPDATA=(Join-Path $homeDir 'Local');APPDATA=(Join-Path $homeDir 'Roaming')
    TEMP=(Join-Path $homeDir 'Temp');TMP=(Join-Path $homeDir 'Temp')
    OLLAMA_HOST="127.0.0.1:$port";OLLAMA_MODELS=$model;OLLAMA_NO_CLOUD='1';OLLAMA_NOPRUNE='1'
    OLLAMA_KV_CACHE_DIR=(Join-Path $homeDir 'Cache');OLLAMA_NUM_PARALLEL='1';OLLAMA_MAX_LOADED_MODELS='1'
    OLLAMA_KEEP_ALIVE='120s';OLLAMA_CONTEXT_LENGTH='4096';OLLAMA_MAX_QUEUE='4';NO_PROXY='127.0.0.1,localhost'
}
foreach($entry in $isolated.GetEnumerator()){$info.Environment[$entry.Key]=$entry.Value}
function Confirm-Listener {
    if($process.HasExited){throw 'review server ended'}
    $bound=@(Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction SilentlyContinue)
    if($bound.Count -ne 1 -or $bound[0].OwningProcess -ne $process.Id -or $bound[0].LocalAddress -ne '127.0.0.1'){
        throw 'listener ownership mismatch'
    }
}
$runner=[Diagnostics.Process]::new()
$started=$running=$false
$phase='launch'
try{
    $started=$process.Start()
    if(!$started){throw 'test server could not start'}
    $stdout=$process.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
    $stderr=$process.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    $phase='ready'
    $wait=[Diagnostics.Stopwatch]::StartNew()
    do{
        if($process.HasExited -or $wait.Elapsed.TotalSeconds -gt 35){throw 'review server not ready'}
        [Threading.Thread]::Sleep(200)
        $bound=@(Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction SilentlyContinue)
    }until($bound.Count)
    Confirm-Listener
    $version=(Invoke-RestMethod -NoProxy -Uri "$origin/api/version" -TimeoutSec 8 -MaximumRedirection 0).version
    if($version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+[.a-z0-9-]*$'){throw 'server version'}
    $catalog=(Invoke-RestMethod -NoProxy -Uri "$origin/api/tags" -TimeoutSec 8 -MaximumRedirection 0).models
    if($catalog.Count -ne 1 -or $catalog[0].name -cne 'qwen2.5:1.5b' -or $catalog[0].digest -ine $pin){throw 'model catalog mismatch'}
    $session=[ordered]@{host_sha256=$Sha256.ToUpperInvariant();version=$version;server_sha256=(Get-FileHash -LiteralPath $ollama).Hash
        private=$true;cloud=$false;manifest=$pin}
    if($Experiment){$session['experiment']='lines-v1'}
    $session|ConvertTo-Json|Set-Content (Join-Path $out 'session.json')
    $phase='controlled translation'
    $child=$runner.StartInfo
    $child.FileName=$test
    $child.WorkingDirectory=$out
    $child.UseShellExecute=$false
    $child.CreateNoWindow=$true
    $child.WindowStyle='Hidden'
    $child.RedirectStandardOutput=$true
    $child.RedirectStandardError=$true
    $child.Environment.Clear()
    foreach($item in $info.Environment.GetEnumerator()){$child.Environment[$item.Key]=$item.Value}
    $child.Environment['LEXIFT_TRANSLATION_PORT']=[string]$port
    $child.Environment['LEXIFT_TRANSLATION_RUN']=$run
    if($Experiment){$child.Environment['LEXIFT_TRANSLATION_EXPERIMENT']=$session.experiment}
    foreach($arg in '--ignored','--exact','controlled_local_translation','--test-threads=1'){$child.ArgumentList.Add($arg)}
    Confirm-Listener
    $running=$runner.Start()
    if(!$running){throw 'could not start test client'}
    $answer=$runner.StandardOutput.ReadToEndAsync()
    $errors=$runner.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    # The expanded matrix is 1176 requests instead of 204, still serial.
    $deadline=if($Experiment){3600000}else{600000}
    if(!$runner.WaitForExit($deadline)){throw 'model test timeout'}
    Confirm-Listener
    if($runner.ExitCode -or $answer.Result -notmatch 'test result: ok\. 1 passed; 0 failed;'){throw 'test receipt incomplete'}
    $variants=@('legacy','current')
    if($Experiment){$variants+=@('ordered','layout')}
    foreach($variant in $variants) {
        foreach($kind in 'native','chat','responses'){
            $report=Get-Content -LiteralPath (Join-Path $out "$variant-$kind.json") -Raw | ConvertFrom-Json
            if(!$report.success -or $report.protocol -cne $kind -or $report.model -cne 'qwen2.5:1.5b'){
                throw 'unsuccessful protocol'
            }
            if($Experiment){
                if($report.samples.Count -ne 50 -or $report.experiment.version -cne $session.experiment -or
                    $report.experiment.profile -cne $variant -or $report.experiment.automatic.Count -ne 48 -or
                    $report.experiment.prompt_sha256 -cnotmatch '^[a-f0-9]{64}$'){throw 'experimental matrix mismatch'}
            }elseif($report.samples.Count -ne 34 -or $report.PSObject.Properties.Name -contains 'experiment'){
                throw 'sample count or mode'
            }
        }
    }
    $phase='done'
}finally{
    try{
        if($running -and !$runner.HasExited){$runner.Kill($true);[void]$runner.WaitForExit(5000)}
        if($started -and !$process.HasExited){$process.Kill($true);[void]$process.WaitForExit(7000)}
        if(($running -and !$runner.HasExited) -or ($started -and !$process.HasExited)){throw 'server still active'}
        # A first launch can generate these two local identity files. The
        # directory was created empty for just this PID. Read neither file.
        foreach($name in 'id_ed25519','id_ed25519.pub'){
            $item=Join-Path $homeDir ".ollama/$name"
            if(Test-Path -LiteralPath $item -PathType Leaf){
                Assert-OwnedPath $item
                Remove-Item -LiteralPath $item -ErrorAction Stop
                if(Test-Path -LiteralPath $item){throw 'test identity cleanup'}
            }
        }
        [ordered]@{stage=$phase;stopped=$true;identity_removed=$true}|ConvertTo-Json|Set-Content (Join-Path $out 'exit.json')
    }finally{$runner.Dispose();$process.Dispose()}
}
Write-Output 'Local protocol checks completed. Review per-sample quality separately.'

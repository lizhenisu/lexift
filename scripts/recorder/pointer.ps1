#Requires -Version 7.4
[CmdletBinding()]
param([switch]$Check, [switch]$Desktop, [string]$Binary, [string]$Sha256, [switch]$WindowCursor)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$oracle=Join-Path $PSScriptRoot 'pointer.py'
$primary='--recording-pointer-proof'
$live='--recording-window-pointer-proof'
$command=if($WindowCursor){$live}else{$primary}
$other=if($WindowCursor){$primary}else{$live}

function Read-CardIds([string]$Line) {
    if ($Line -cnotmatch '\Aready ([1-9][0-9]{0,18}) ([1-9][0-9]{0,18})\z' -or $Matches[1] -ceq $Matches[2]) {
        throw 'card handshake'
    }
    return @{96=[long]$Matches[1];120=[long]$Matches[2]}
}

if ($Check -and !$Desktop -and !$WindowCursor -and !$PSBoundParameters.ContainsKey('Binary') -and !$PSBoundParameters.ContainsKey('Sha256')) {
    $ids=Read-CardIds 'ready 1201 1202'
    if ($ids[96] -ne 1201 -or $ids[120] -ne 1202) {throw 'card selection'}
    foreach ($line in 'ready 1 1','ready 0 2','ready -3 1','ready 01 2','ready 3 4 5','ready 4') {
        $rejected=$false
        try {[void](Read-CardIds $line)} catch {$rejected=$true}
        if (!$rejected) {throw 'ambiguous card accepted'}
    }
    & python -I -B $oracle --check
    if ($LASTEXITCODE) {throw 'synthetic checks'}
    return
}
if ($Check -or !$Desktop -or !$Binary -or !$IsWindows -or $Sha256 -cnotmatch '\A[A-F0-9]{64}\z') {
    throw 'choose -Check or -Desktop -Binary -Sha256 on Windows'
}

# WGC only sees the approved card. The separate window test additionally
# requires its dedicated binary, command, arm and receipt type. The default
# proof must not touch the desktop pointer.
function New-ProofProcess([string]$Path,[string[]]$Arguments,[string]$Challenge='') {
    $child=[Diagnostics.Process]::new()
    $start=$child.StartInfo
    $start.FileName=$Path
    $start.WorkingDirectory=$root
    $start.UseShellExecute=$false
    $start.WindowStyle='Hidden'
    $start.CreateNoWindow=$true
    $start.RedirectStandardInput=$true
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardError=$true
    foreach ($name in 'LEXIFT_POINTER_PROOF_ID','LEXIFT_RECORDING_FIXTURE','FFREPORT') {
        [void]$start.Environment.Remove($name)
    }
    $start.Environment['TMP']=$temp
    $start.Environment['TEMP']=$temp
    $start.Environment['OPENBLAS_NUM_THREADS']='1'
    if ($Challenge) {
        $start.Environment['LEXIFT_RECORDING_FIXTURE']='controlled'
        if ($Challenge -cne 'source') {$start.Environment['LEXIFT_POINTER_PROOF_ID']=$Challenge}
    }
    foreach ($item in $Arguments) {$start.ArgumentList.Add($item)}
    if (!$child.Start()) {$child.Dispose();throw 'launch'}
    return $child
}

function Close-ProofProcess([Diagnostics.Process]$Child) {
    try {
        if (!$Child.HasExited) {
            $Child.Kill($true)
            if (!$Child.WaitForExit(5000)) {throw 'worker timeout'}
        }
    } finally {$Child.Dispose()}
}

function Receive-ProofLine([Diagnostics.Process]$Child) {
    $line=$Child.StandardOutput.ReadLineAsync()
    if (!$line.Wait(12000) -or $null -eq $line.Result -or $line.Result.Length -gt 128) {throw 'reply'}
    return $line.Result
}

function Write-ProofEntry([string]$Name,$Record) {
    if ([Lexift.Installation.Native]::Inspect($folder,$true) -cne $folderId) {throw 'evidence identity'}
    $bytes=[Text.Encoding]::UTF8.GetBytes(($Record | ConvertTo-Json -Compress -Depth 6))
    $file=[IO.File]::Open((Join-Path $folder $Name),[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try {$file.Write($bytes)} finally {$file.Dispose()}
}

function Invoke-Oracle([ValidateSet('--binary','--verify')][string]$Mode) {
    $op=if($WindowCursor){'--window-'+$Mode.Substring(2)}else{$Mode}
    $review=New-ProofProcess $python @('-I','-B',$oracle,$op,$token,$dpi)
    try {
        $review.StandardInput.Close()
        if (!$review.WaitForExit(90000)) {throw 'review timeout'}
        $text=$review.StandardOutput.ReadLine()
        if (!$text -or $text.Length -gt 1024 -or $review.StandardOutput.Peek() -ne -1) {throw 'review output'}
        $answer=$text | ConvertFrom-Json -AsHashtable
        if ($review.ExitCode -ne 0) {
            if ($answer.error -cmatch '\A[A-Za-z0-9 ]{1,80}\z') {$script:phase="reject $($answer.error)"}
            throw 'review rejected'
        }
        if ($answer.sha256 -cne $hash -or $answer.dpi -ne $dpi -or
            $answer.window_cursor -isnot [bool] -or $answer.window_cursor -ne [bool]$WindowCursor) {
            throw 'mismatched verification'
        }
        return $answer
    } finally {Close-ProofProcess $review}
}

function Assert-ProofScope {
    if ([Lexift.Installation.Native]::Inspect($folder,$true) -cne $folderId -or
        [Lexift.Installation.Native]::Inspect($location,$true) -cne $locationId -or
        [Lexift.Installation.Native]::Inspect($exe,$false) -cne $exeId -or
        [Lexift.Installation.Native]::Inspect($arm,$false) -cne $armId -or ([IO.FileInfo]$arm).Length -ne 0) {
        throw 'scope changed'
    }
}

function Invoke-ProofHost([long]$Window,[string]$Challenge,[int]$Expected,[string]$Action=$command) {
    Assert-ProofScope
    if ($source.HasExited -or [IO.Directory]::GetFileSystemEntries($location).Count -ne 2) {throw 'stale host'}
    $test=New-ProofProcess $exe @($Action,$token,$dpi,$source.Id,$Window) $Challenge
    try {
        $test.StandardInput.Close()
        if (!$test.WaitForExit(60000)) {throw 'host timeout'}
        if ($test.ExitCode -ne $Expected) {
            $script:phase+=" exit $($test.ExitCode)"
            $diagnostic=$test.StandardError.ReadLine()
            if($WindowCursor -and $diagnostic -cmatch '\Awindow-proof-check ([1-9][0-9]{0,4})\z'){
                $script:phase+=" check $($Matches[1])"
            }
            throw 'host result'
        }
    } finally {Close-ProofProcess $test}
    Assert-ProofScope
    if ($source.HasExited) {throw 'source retired'}
    if ($Expected -eq 71) {
        if ([IO.Directory]::GetFileSystemEntries($location).Count -ne 2) {throw 'unarmed write'}
    } else {
        $ready=Join-Path $location 'pointer-proof-ready'
        $ack="Lexift Next v1 $command`n"
        if (![Lexift.Installation.Native]::Inspect($ready,$false) -or ([IO.FileInfo]$ready).Length -ne $ack.Length -or
            [IO.File]::ReadAllText($ready,[Text.Encoding]::ASCII) -cne $ack) {
            throw 'test mode was not acknowledged'
        }
    }
}

$folderId=$null
$phase='preflight'
$dpi=0
try {
    $binaryPath=[IO.Path]::GetFullPath($Binary,$root)
    $target=Join-Path $root 'target'
    if (!$binaryPath.StartsWith($target+'\',[StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetFileName($binaryPath) -cne 'lexift-next.exe') {throw 'controlled binary only'}
    Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')
    $hash=[Lexift.Installation.Native]::Hash($binaryPath)
    if ($hash -cne $Sha256) {throw 'not the verified build'}
    $python=(Get-Command python -CommandType Application | Select-Object -First 1).Source
    $pwsh=Join-Path $PSHOME 'pwsh.exe'
    $card=Join-Path $PSScriptRoot 'Surface.cs'
    $sourceScript=Join-Path $PSScriptRoot 'source.ps1'
    $cardHash=[Lexift.Installation.Native]::Hash($card)
    $sourceHash=[Lexift.Installation.Native]::Hash($sourceScript)
    $oracleHash=[Lexift.Installation.Native]::Hash($oracle)
    $stamp=[DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ')
    $runs=Join-Path $target 'm14/pointer'
    $profiles=Join-Path $target 'm3/profiles'
    foreach ($dir in $runs,$profiles) {
        if (![Lexift.Installation.Native]::Inspect($dir,$true)) {[void][IO.Directory]::CreateDirectory($dir)}
        if (![Lexift.Installation.Native]::Inspect($dir,$true)) {throw 'test folder'}
    }
    $folder=Join-Path $runs $stamp
    $temp=Join-Path $folder 'temp'
    [void](New-Item -ItemType Directory -Path $folder -ErrorAction Stop)
    $folderId=[Lexift.Installation.Native]::Inspect($folder,$true)
    if (!$folderId) {throw 'evidence folder'}
    [void](New-Item -ItemType Directory -Path $temp -ErrorAction Stop)
    if (![Lexift.Installation.Native]::Inspect($temp,$true)) {throw 'temp folder'}
    Write-ProofEntry 'session.json' ([ordered]@{schema=1;window_cursor=[bool]$WindowCursor;host=$hash;source=$sourceHash;card=$cardHash;oracle=$oracleHash})
    Write-Host "pointer-$stamp"
    foreach ($dpi in 96,120) {
        $phase='private copy'
        $token=[Guid]::NewGuid().ToString('N')
        $location=Join-Path $profiles $token
        Write-ProofEntry "scope-$dpi.json" @{dpi=$dpi;test=$token}
        [void](New-Item -ItemType Directory -Path $location -ErrorAction Stop)
        $locationId=[Lexift.Installation.Native]::Inspect($location,$true)
        if (!$locationId) {throw 'test scope'}
        $exe=Join-Path $location 'lexift-next-pointer-proof.exe'
        [IO.File]::Copy($binaryPath,$exe,$false)
        $exeId=[Lexift.Installation.Native]::Inspect($exe,$false)
        $armFile=if($WindowCursor){"pointer-proof-arm-window-$dpi"}else{"pointer-proof-arm-$dpi"}
        $arm=Join-Path $location $armFile
        [IO.File]::Open($arm,[IO.FileMode]::CreateNew).Dispose()
        $armId=[Lexift.Installation.Native]::Inspect($arm,$false)
        if (!$armId -or !$exeId) {throw 'missing launch files'}
        $hold=[IO.File]::Open($exe,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
        try {
            $phase='test binary'
            if ([Lexift.Installation.Native]::FileIdentity($hold.SafeFileHandle) -cne $exeId -or
                [Lexift.Installation.Native]::Hash($exe) -cne $hash) {throw 'wrong copy'}
            Assert-ProofScope
            [void](Invoke-Oracle '--binary')
            $phase='controlled source'
            if ([Lexift.Installation.Native]::Hash($card) -cne $cardHash -or
                [Lexift.Installation.Native]::Hash($sourceScript) -cne $sourceHash) {throw 'source changed'}
            $source=New-ProofProcess $pwsh @('-NoProfile','-NonInteractive','-File',$sourceScript,'-HostFixture') 'source'
            try {
                $cards=Read-CardIds (Receive-ProofLine $source)
                $source.StandardInput.WriteLine("behind $dpi")
                if ((Receive-ProofLine $source) -cne 'ok') {throw 'passive source'}
                $phase='wrong pointer mode'
                Invoke-ProofHost $cards[$dpi] $token 71 $other
                $phase='nonce rejection'
                Invoke-ProofHost $cards[$dpi] ([Guid]::NewGuid().ToString('N')) 71
                $phase='other monitor rejection'
                Invoke-ProofHost $cards[(216 - $dpi)] $token 71
                $phase='capture'
                Invoke-ProofHost $cards[$dpi] $token 0
                $phase='card retirement'
                $source.StandardInput.WriteLine('quit')
                $source.StandardInput.Close()
                if (!$source.WaitForExit(7000) -or $source.ExitCode) {throw 'card exit'}
            } finally {Close-ProofProcess $source}
            $phase='decode'
            Assert-ProofScope
            $leases=[System.Collections.Generic.List[IO.FileStream]]::new()
            try {
                foreach ($name in 'pointer-proof-ready','pointer-proof-complete.json','pointer-proof-clip.mp4') {
                    $path=Join-Path $location $name
                    $id=[Lexift.Installation.Native]::Inspect($path,$false)
                    if (!$id) {throw 'missing proof'}
                    $file=[IO.File]::Open($path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
                    $leases.Add($file)
                    if ([Lexift.Installation.Native]::FileIdentity($file.SafeFileHandle) -cne $id) {throw 'proof identity'}
                }
                $verified=Invoke-Oracle '--verify'
                if ($verified.clip -cne [Lexift.Installation.Native]::Hash((Join-Path $location 'pointer-proof-clip.mp4')) -or
                    $verified.decoded -lt 90 -or $verified.decoded -gt 180 -or $verified.rate -lt 27 -or
                    $verified.poses.tail -ne 1 -or $verified.poses.hidden -lt 9) {throw 'verification fields'}
                Assert-ProofScope
                Write-ProofEntry "verified-$dpi.json" $verified
            } finally {foreach ($file in $leases) {$file.Dispose()}}
            Write-Host "verified $dpi frames $($verified.decoded)"
        } finally {$hold.Dispose()}
    }
    $phase='closure'
    if ([Lexift.Installation.Native]::Hash($oracle) -cne $oracleHash -or
        [Lexift.Installation.Native]::Hash($card) -cne $cardHash -or
        [Lexift.Installation.Native]::Hash($sourceScript) -cne $sourceHash -or
        [Lexift.Installation.Native]::Hash($binaryPath) -cne $hash) {throw 'input changed'}
    Write-ProofEntry 'complete.json' @{displays=2;rejected=6;silent=$true;window_cursor=[bool]$WindowCursor}
} catch {
    if ($folderId) {
        try {Write-ProofEntry 'failure.json' @{dpi=$dpi;stage=$phase}} catch {}
    }
    throw "Pointer proof failure at $dpi $phase"
}

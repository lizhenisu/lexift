#Requires -Version 7.4
[CmdletBinding()]
param(
    [ValidateSet('Check','Audio','Desktop','All')][string]$Mode = 'Check',
    [ValidateSet(96,120)][int[]]$Dpi = @(96,120)
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or -not [Environment]::Is64BitProcess) { throw 'Windows x64 is required' }
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$when = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$run = "target/m8/translation-platform-$when"
$log = Join-Path $root "$run/results.jsonl"
New-Item -ItemType Directory -Path (Split-Path $log -Parent) | Out-Null
Write-Host "Evidence $run"
Push-Location $root
try {
    cargo build --locked --offline --release -p lexift-platform --features native-tests --example translation_platform --target-dir target/platform-check
    if ($LASTEXITCODE -ne 0) { throw 'controlled release build failed' }
    $binary = Join-Path $root 'target/platform-check/release/examples/translation_platform.exe'
    $sha = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash
    function Write-Case([string]$caseName,[string]$line) {
        $row = [ordered]@{ case=$caseName; result=$line; sha256=$sha }
        [IO.File]::AppendAllText($log,(ConvertTo-Json -InputObject $row -Compress)+[Environment]::NewLine)
        Write-Host "$caseName $line"
    }
    function New-Probe([string]$name,[string[]]$arguments) {
        $proc = [Diagnostics.Process]::new()
        $launch = $proc.StartInfo
        $launch.FileName = $name
        $launch.UseShellExecute = $false
        $launch.WindowStyle = 'Hidden'
        $launch.CreateNoWindow = $true
        $launch.RedirectStandardInput = $true
        $launch.RedirectStandardOutput = $true
        $launch.RedirectStandardError = $true
        foreach ($item in $arguments) { $launch.ArgumentList.Add($item) }
        return $proc
    }
    function Invoke-Probe([string]$caseName,[string[]]$arguments) {
        if ((Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash -ne $sha) { throw 'binary changed' }
        $probe = New-Probe $binary $arguments
        $probe.StartInfo.Environment['LEXIFT_FIXTURE_MOUSE'] = '7' + [guid]::NewGuid().ToString('N').Substring(1,7)
        $launched = $false
        try {
            $launched = $probe.Start()
            if (-not $launched) { throw 'probe startup' }
            $out = $probe.StandardOutput.ReadToEndAsync()
            $errors = $probe.StandardError.ReadToEndAsync()
            if (-not $probe.WaitForExit(65000)) { throw 'probe timeout' }
            $lines = ($out.GetAwaiter().GetResult()+[Environment]::NewLine+$errors.GetAwaiter().GetResult()) -split '\r?\n'
            $passed = 0
            foreach ($line in $lines) {
                if (-not $line) {continue}
                if ($line -cnotmatch '^(passed|unavailable|failed) [A-Za-z0-9= -]{1,160}$') {
                    throw 'unexpected diagnostic'
                }
                Write-Case $caseName $line
                if ($line.StartsWith('passed ')) { $passed++ }
            }
            if ($probe.ExitCode -ne 0 -or $passed -lt 4) { throw 'controlled probe incomplete' }
        } finally {
            if ($launched -and -not $probe.HasExited) { $probe.Kill($true); [void]$probe.WaitForExit(3000) }
            $probe.Dispose()
        }
    }
    function Test-ControlledEdit([int]$scale) {
        $id = 'Local\LexiftContext-' + [guid]::NewGuid().ToString('N')
        $stop = [Threading.EventWaitHandle]::new($false,'ManualReset',$id)
        $ownerFile = Join-Path $root 'scripts/context/edit-owner.ps1'
        $owner = New-Probe (Join-Path $PSHOME 'pwsh.exe') @(
            '-NoProfile','-NonInteractive','-File',$ownerFile,'-StopEvent',$id,'-MonitorDpi',"$scale",'-IdentifyEdit'
        )
        # Keep the console hidden. Its explicitly controlled EDIT must remain
        # visible, including its first ShowWindow call for focus acquisition.
        $owner.StartInfo.WindowStyle = 'Normal'
        $launched = $false
        $healthy = $false
        try {
            $launched = $owner.Start()
            if (-not $launched) { throw 'editor startup' }
            $ready = $owner.StandardOutput.ReadLineAsync()
            if (-not $ready.Wait(15000)) { throw 'editor startup timeout' }
            if ($ready.Result -cmatch '^failed [0-9]{1,4} [a-zA-Z]{1,64}$') {
                Write-Case "desktop-$scale" $ready.Result
                throw 'editor startup failure'
            }
            if ($ready.Result -notmatch '^ready ([1-9][0-9]{0,16})$') { throw 'controlled editor unavailable' }
            $edit = $Matches[1]
            if ($owner.HasExited) { throw 'controlled editor retired' }
            Invoke-Probe "desktop-$scale" @('--controlled-edit',[string]$owner.Id,$edit,"$scale")
            $healthy = $true
        } catch {
            Write-Case "desktop-$scale" 'failed controlled-editor-stage'
            throw
        } finally {
            [void]$stop.Set()
            if ($launched -and -not $owner.WaitForExit(3000)) { $owner.Kill($true); [void]$owner.WaitForExit(3000) }
            $status = if ($launched) { $owner.ExitCode } else { -1 }
            $owner.Dispose()
            $stop.Dispose()
            if ($healthy -and $status -ne 0) { throw 'editor did not exit cleanly' }
        }
    }
    Write-Case 'build' 'passed release'
    if ($Mode -in @('Audio','All')) { Invoke-Probe 'memory' @('--speech-memory') }
    if ($Mode -in @('Desktop','All')) {
        foreach ($scale in $Dpi) { Test-ControlledEdit $scale }
    }
} finally { Pop-Location }

#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace System.Windows.Automation
using namespace System.IO.Compression
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][string]$Archives,
    [ValidateSet('en','zh')][string]$Language='zh',
    [ValidateRange(0,160)][int]$Cycles=2,
    [ValidateSet('None','Seam','Gap','Late')][string]$RegionAudit='None',
    [ValidateSet(96,120)][int]$AuditDpi=120,
    [switch]$Idle,
    [switch]$Retirement,
    [ValidateSet('None','Observe','Offer')][string]$HeapTrial='None',
    [ValidatePattern('\A[A-F0-9]{64}\z')][string]$AppSha256,
    [ValidatePattern('\A[A-F0-9]{64}\z')][string]$SourceSha256,
    [switch]$FirstUse,
    [switch]$SetupOnly,
    [switch]$Check
)
if ($Retirement) {
    if (!$AppSha256 -or !$SourceSha256 -or $Idle -or $FirstUse -or $SetupOnly -or $RegionAudit -ne 'None' -or
        $PSBoundParameters.ContainsKey('Cycles') -or $PSBoundParameters.ContainsKey('AuditDpi')) {
        throw 'run retirement separately with both executable digests'
    }
    $Language=$Language.ToLowerInvariant()
    $Cycles=0
} elseif ($AppSha256 -or $SourceSha256 -or $HeapTrial -ne 'None') {throw 'retirement parameters only'}
if ($RegionAudit -ne 'None') {
    if ($Idle -or $FirstUse -or $SetupOnly -or $Check -or $PSBoundParameters.ContainsKey('Cycles') -or
        ($RegionAudit -ne 'Late' -and $PSBoundParameters.ContainsKey('AuditDpi'))) {
        throw 'run region observations separately from normal recognition checks'
    }
    $Language=$Language.ToLowerInvariant()
    $Cycles=0
}
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../ocr/source.ps1')
. (Join-Path $PSScriptRoot '../ocr-settings/integrity.ps1')
. (Join-Path $PSScriptRoot '../translator/checks.ps1')
. (Join-Path $PSScriptRoot 'session.ps1')
. (Join-Path $PSScriptRoot 'workflow.ps1')
if ($RegionAudit -ne 'None' -or $Retirement) {
    . (Join-Path $PSScriptRoot 'audit.ps1')
}
if ($Retirement) { . (Join-Path $PSScriptRoot 'retirement.ps1') }
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable=[IO.Path]::GetFullPath($Binary,$root)
Assert-OcrPath $executable (Join-Path $root 'target')
$leases=[Collections.Generic.List[IO.Stream]]::new()
$catalogs=@{}
$archiveRoot=$null
$stage='setup'
if ($SetupOnly) {$FirstUse=$true}
$done=$false
$desktopSource=$null
$app=$null
$source=$null
$server=$null
$previous=$null
$cursor=$null
$lastTree=@{}
$locale=$Language
$overlayTitle=if ($Language -eq 'zh') {'Lexift Next · 框选翻译'} else {'Lexift Next · Screen translation'}
$settingsTitle=if ($Language -eq 'zh') {'Lexift Next · 设置'} else {'Lexift Next · Settings'}
$title=if ($Language -eq 'zh') {'Lexift Next · 翻译'} else {'Lexift Next · Translation'}
$resultsTitle=if ($Language -eq 'zh') {'Lexift Next · 识别结果'} else {'Lexift Next · Recognized text'}
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $root "target/m9/recognition/$stamp"
$requests=Join-Path $evidence 'requests.jsonl'
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/m9/recognition/$stamp"
try {
    if ($RegionAudit -ne 'None') { Assert-RegionBinary; $stage='setup' }
    Open-OcrArchives
    if ($Retirement) { Lock-RetirementInputs; $stage='setup' }
    if ($Check) { Write-Host 'Verified input archives';return }
    $previous=[Desktop]::UsePhysicalCoordinates()
    $cursor=[Desktop]::Cursor()
    $displays=@([Desktop]::Displays())
    if ($displays.Count -ne 2 -or 96 -notin $displays.Dpi -or 120 -notin $displays.Dpi) {
        if ($RegionAudit -ne 'None') {$stage='audit-topology-unavailable'}
        throw 'two DPI displays required'
    }
    foreach ($key in 32,88,84) {if (-not [Lexift.Background.Source]::Free(1,$key)) {throw 'test binding occupied'}}
    $uiaCache=New-Cache
    $source=[Lexift.Background.Source]::new()
    $server=[Diagnostics.Process]::new()
    $info=$server.StartInfo
    $info.FileName=(Get-Command python -CommandType Application|Select-Object -First 1).Source
    $info.WorkingDirectory=$evidence
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.RedirectStandardInput=$true
    $info.RedirectStandardOutput=$true
    $info.RedirectStandardError=$true
    foreach ($opt in '-B','-I',(Join-Path $PSScriptRoot '../translator/fixture.py')) { $info.ArgumentList.Add($opt) }
    if (-not $server.Start()) { throw 'local fixture start' }
    $reply=$server.StandardOutput.ReadLineAsync()
    if (-not $reply.Wait(3600) -or $reply.Result -notmatch '^[1-9][0-9]{2,4}$') { throw 'fixture port' }
    $port=[int]$reply.Result
    Set-TestProfile "o${Language}96"
    if (Test-Path -LiteralPath $directory) {throw 'profile collision'}
    New-Item -ItemType Directory -Path $directory | Out-Null
    $profileKey=[Lexift.Installation.Native]::Inspect($directory,$true)
    $ocrRoot=Join-Path $directory 'ocr'
    if (-not $FirstUse) { Install-RecognitionInput }
    $tag=if ($Language -eq 'zh') {'zh-CN'} else {'en'}
    $mode=if ($Language -eq 'zh') {'light'} else {'dark'}
    [IO.File]::WriteAllText($configuration,@"
version = 1
language = "$tag"
theme = "$mode"
accent = "lavender"
hotkey = "Alt+Space"
first_tip_shown = true
show_recent = true
recent_limit = 5
"@)
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    if ($FirstUse) {
        # Withhold even the test capture grant. Use a normal foreground
        # fixture until the missing-package and disabled-service checks pass.
        $stage='pre-install'
        Set-TestFocus
        $app=New-Launch @("--$Language",'--background','--test-selection-source',[string]$PID,'--test-translation-port',[string]$port)
        $ready=Join-Path $directory 'ready'
        $timer=[Diagnostics.Stopwatch]::StartNew()
        do {
            if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 7000) {throw 'setup launch failed'}
            [Threading.Thread]::Sleep(20)
        } until ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
        Wait-KeyState 84 $false
        Test-SetupAndKeys
        Quit-FromPanel
        Wait-KeyState 84 $true
        if ($SetupOnly) {
            Write-Record 'result.json' @{status='passed'; requests=(Get-RequestCount); setup_only=$true}
            Write-Host 'First use passed'
            return
        }
        Install-RecognitionInput
    }
    $stage='color-cards'
    $desktopSource=if ($Retirement) {
        Start-OcrSource -Dpi 120 -RecognitionStamp $stamp -ExpectedHash $SourceSha256
    } else { Start-OcrSource -Dpi 120 }
    $setup=@{hash=(Get-FileHash -LiteralPath $executable).Hash; owner='controlled'; physical_source='fixture HWND'; language=$Language; cycles=$Cycles}
    if ($RegionAudit -ne 'None') { New-RegionAudit $setup }
    if ($Retirement) {
        $setup.retirement=$true
        $setup.source_sha256=$SourceSha256
        if ($HeapTrial -ne 'None') {
            Assert-OcrProfile
            $setup.heap=$HeapTrial.ToLowerInvariant()
            $probe=Join-Path $directory 'ocr-heap-probe'
            New-Item -ItemType Directory -Path $probe -ErrorAction Stop | Out-Null
            $probeKey=[Lexift.Installation.Native]::Inspect($probe,$true)
            if (!$probeKey) {throw 'heap scope'}
            [IO.File]::Open((Join-Path $probe $setup.heap),'CreateNew','Write','None').Dispose()
        }
    }
    Write-Record 'setup.json' $setup
    $stage='launch'
    $app=New-Launch @("--$Language",'--background','--test-ocr-source',$desktopSource.Argument,'--test-translation-port',[string]$port)
    $ready=Join-Path $directory 'ready'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 7000) {throw 'isolated launch failed'}
        [Threading.Thread]::Sleep(20)
    } until ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    Wait-KeyState 84 $false
    if ($RegionAudit -ne 'None') {
        Test-RegionAudit
    } elseif ($Retirement) {
        Test-RecognitionRetirement
    } else {
        if ($FirstUse) { Test-RegionFromPanel }
        foreach ($scale in 120,96) {
            $origin=$displays|Where-Object Dpi -eq $scale|Select-Object -First 1
            Test-Recognition $scale
            Write-Host "Passed $Language $scale DPI"
        }
    }
    for ($index=0;$index -lt $Cycles;++$index) {
        $scale=if ($index%2) {120}else{96}
        $stage="cycle-$index"
        $pair=Open-Region $scale
        Send-Key $pair.main 27
        Wait-RegionClosed $pair
        if ($index%5 -eq 0 -or $index -eq $Cycles-1) { Save-RecognitionUsage $stage }
    }
    Stop-OcrSource $desktopSource
    $desktopSource=$null
    if ($Idle) {
        $stage='recognition-retirement'
        Save-RecognitionUsage 'before-retirement'
        foreach($wait in 250,750,2000,7000){
            [Threading.Thread]::Sleep($wait)
            Save-RecognitionUsage "settled-after-another-$wait"
        }
        $timer=[Diagnostics.Stopwatch]::StartNew()
        while (-not [IO.File]::Exists((Join-Path $directory 'ocr-released'))) {
            if ($app.HasExited -or $timer.Elapsed.TotalSeconds -gt 130) {throw 'OCR still loaded'}
            [Threading.Thread]::Sleep(800)
        }
        if ([IO.File]::ReadAllText((Join-Path $directory 'ocr-released')) -cne [string]$app.Id) {throw 'wrong retirement identity'}
        Save-RecognitionUsage 'after-retirement'
    }
    $stage='quit'
    Quit-FromPanel
    Wait-KeyState 84 $true
    if ($RegionAudit -ne 'None') { Confirm-RegionAudit }
    if ($Retirement) {
        $stage='retirement-proof'
        $verification=python -I -B (Join-Path $PSScriptRoot 'retirement.py') --measure $stamp $AppSha256 $SourceSha256
        if ($LASTEXITCODE) {throw 'invalid retirement evidence'}
        Write-Record 'retirement.json' ($verification | ConvertFrom-Json)
    }
    Write-Record 'result.json' @{status='passed'; requests=(Get-RequestCount); user_desktop=$false; idle=[bool]$Idle}
    $done=$true
} catch {
    $row=@{stage=$stage; status='failed'; code=$_.Exception.GetBaseException().GetType().Name;
        sites=@($_.ScriptStackTrace -split "`n"|ForEach-Object{if($_ -match '([a-zA-Z0-9_-]+\.ps1): line (\d+)'){"$($Matches[1])@$($Matches[2])"}})}
    if ($null -ne $app -and $app.HasExited) {
        $row.exit=$app.ExitCode
        if ($app.FixtureError.Result -match '([a-z_0-9]+\.rs:\d+:\d+)'){$row.panic=$Matches[1]}
    }
    if ($RegionAudit -ne 'None' -and $stage -eq 'audit-topology-unavailable') {
        $row.status='not-covered'
    }
    Write-Record 'result.json' $row
    throw "OCR check failed at $stage ($($row.sites))"
} finally {
    try {
        if ($null -ne $app) {
            if (-not $app.HasExited) {$app.Kill(); [void]$app.WaitForExit(4000)}
            $app.Dispose()
        }
        if ($null -ne $desktopSource) {Stop-OcrSource $desktopSource}
    } finally {
        if ($null -ne $source) {$source.Dispose()}
        if ($null -ne $server) {
            if (-not $server.HasExited) {$server.StandardInput.Close();if (-not $server.WaitForExit(2500)) {$server.Kill(); [void]$server.WaitForExit(1500)}}
            $server.Dispose()
        }
        foreach ($lease in $leases) {$lease.Dispose()}
        if ($null -ne $cursor) {[Desktop]::Move($cursor.X,$cursor.Y)}
        if ($null -ne $previous) {[Desktop]::RestoreCoordinates($previous)}
    }
}

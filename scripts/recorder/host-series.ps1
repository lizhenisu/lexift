#Requires -Version 7.4
using namespace Lexift.Installation
<#
.SYNOPSIS
    Compare two verified native-tests builds on the same desktop, in ABBA order.
.DESCRIPTION
    Default is a read-only preflight. -Desktop runs eight complete 40-cycle
    sessions using only the controlled windows and synthetic system input.
    Use an idle, unlocked, dedicated test session. A single failure stops
    the sequence. Never join parts of two series to clear a failed run.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$ReferenceSha256,
    [Parameter(Mandatory)][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$CurrentSha256,
    [switch]$Desktop,
    [switch]$BusyAnnotation
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$area=Join-Path $root 'target/m14'
$prior=$ReferenceSha256.ToUpperInvariant()
$current=$CurrentSha256.ToUpperInvariant()
if ($prior -ceq $current) {throw 'expected distinct host builds'}
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')

. (Join-Path $PSScriptRoot 'host-trace.ps1')

function Open-SeriesImage([string]$Digest) {
    $path=Join-Path $area ('bin/host-'+$Digest.Substring(0,12)+'.exe')
    $key=[Native]::Inspect($path,$false)
    if (!$key) {throw 'missing isolated host'}
    $file=[IO.File]::Open($path,'Open','Read','Read')
    try {
        if ($file.Length -le 0 -or $file.Length -gt 180MB -or
            [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($file)) -cne $Digest -or
            [Native]::Inspect($path,$false) -cne $key) {throw 'host identity changed'}
        $file.Position=0
        $remaining=@('target/m3/profiles','record-timing','missing test profile','live testing requires an isolated profile')
        $tail=''
        $bytes=[byte[]]::new(131072)
        while ($remaining.Count -and ($n=$file.Read($bytes,0,$bytes.Length))) {
            $text=$tail+[Text.Encoding]::ASCII.GetString($bytes,0,$n)
            $remaining=@($remaining|Where-Object {!$text.Contains($_,[StringComparison]::Ordinal)})
            $tail=$text.Substring([Math]::Max(0,$text.Length-64))
        }
        if ($remaining.Count) {throw 'missing native timing support'}
        return [pscustomobject]@{path=$path;key=$key;lease=$file;sha=$Digest}
    } catch {
        $file.Dispose()
        throw
    }
}

function Confirm-SeriesIdle {
    $blocked=@('lexift-next*','测试 Lexift Next','host-*','desktop_probe','record_probe','freeze',
        'lexift-r10-isolated','occlusion_probe','wgc_probe','preview_clock*','receipts','row_probe',
        'cargo','rustc','cl','link','ffmpeg','ffprobe')
    if (@(Get-Process -Name $blocked -ErrorAction SilentlyContinue).Count) {
        throw 'another native test, compiler, decoder or application is active'
    }
}

function Write-SeriesReceipt([string]$Name,$Details) {
    if ([Native]::Inspect($out,$true) -cne $outKey) {throw 'evidence folder changed'}
    $json=$Details|ConvertTo-Json -Depth 5 -Compress
    $stream=[IO.File]::Open((Join-Path $out $Name),'CreateNew','Write','None')
    try {
        $data=[Text.Encoding]::UTF8.GetBytes($json)
        $stream.Write($data,0,$data.Length)
    } finally {$stream.Dispose()}
}

function Invoke-SeriesSession([int]$Index,[string]$Arm,[int]$Dpi) {
    Confirm-SeriesIdle
    $image=$images[$Arm]
    $language=if ($Dpi -eq 96) {'en'} else {'zh'}
    if ([Native]::Inspect($image.path,$false) -cne $image.key) {throw 'host changed'}
    $script:phase='host'
    $id="$Index-$Arm-$Dpi"
    $log=Join-Path $out "$id.log"
    Write-Host "Starting $id"
    $arguments=@('-Desktop','-Binary',$image.path,'-Dpi',$Dpi,'-Language',$language,
        '-Cycles',40,'-TimingMatrix','-Audio','-SyntheticInput','System')
    if ($BusyAnnotation) {$arguments+='-BusyAnnotation'}
    pwsh -NoProfile -NonInteractive -File (Join-Path $PSScriptRoot 'host.ps1') @arguments *> $log
    $code=$LASTEXITCODE
    if ([string](Get-Content -LiteralPath $log -Head 1) -cnotmatch '^Evidence target/m14/host/([0-9]{8}T[0-9]{6}[.][0-9]{7}Z)$') {
        throw 'no isolated session'
    }
    $script:session=$Matches[1]
    Write-Host "Evidence target/m14/host/$session"
    if ($code) {throw 'incomplete desktop session'}
    $dir=Join-Path $area "host/$session"
    if (![Native]::Inspect($dir,$true)) {throw 'missing session'}
    $config=Get-Content (Join-Path $dir 'setup.json') -Raw|ConvertFrom-Json
    if ($config.sha256 -cne $image.sha -or $config.dpi -ne $Dpi -or $config.language -cne $language -or
        $config.busy_annotation -ne [bool]$BusyAnnotation -or $config.busy_bindings -or
        $config.cycles -ne 40 -or !$config.timing_matrix -or $config.scene_proof -or
        !$config.audio -or $config.synthetic_input -cne 'System' -or
        (Get-Content (Join-Path $dir 'result.json') -Raw|ConvertFrom-Json).status -cne 'passed') {
        throw 'session evidence mismatch'
    }
    foreach ($step in 'host-output','host-lifetime') {
        $script:phase=$step
        python -B (Join-Path $PSScriptRoot "$step.py") $session *> (Join-Path $out "$id-$step.log")
        if ($LASTEXITCODE) {throw 'output or retirement failed'}
    }
    $hashes=[ordered]@{}
    foreach ($artifact in 'setup.json','recording-timing.jsonl','host-decode.json','lifetime-review.json','result.json') {
        $hashes[$artifact]=[Native]::Hash((Join-Path $dir $artifact))
    }
    Write-SeriesReceipt "$Index.json" @{index=$Index;arm=$Arm;dpi=$Dpi;session=$session;sha256=$image.sha;files=$hashes}
    $stamps[$Arm].Add($session)
}

$images=@{}
try {
    $images.reference=Open-SeriesImage $prior
    $images.current=Open-SeriesImage $current
    $sequence='reference','current','current','reference'
    $screens=96,120,120,96,96,120,120,96
    if (!$Desktop) {Write-Host 'Both timing hosts verified. No desktop access.';return}
    Confirm-SeriesIdle
    $parent=Join-Path $area 'series'
    if (![Native]::Inspect($parent,$true)) {[void][IO.Directory]::CreateDirectory($parent)}
    if (![Native]::Inspect($parent,$true)) {throw 'series directory not available'}
    $run=[DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ')
    $out=Join-Path $parent $run
    [void](New-Item -ItemType Directory -Path $out)
    $outKey=[Native]::Inspect($out,$true)
    if (!$outKey) {throw 'unverified output'}
    Write-Host "Evidence target/m14/series/$run"
    Write-SeriesReceipt 'plan.json' @{reference=$prior;current=$current;order=$sequence;dpi=$screens;cycles=40
        busy_annotation=[bool]$BusyAnnotation}
    $stamps=@{reference=[Collections.Generic.List[string]]::new();current=[Collections.Generic.List[string]]::new()}
    $phase='start'
    $session=$null
    $index=0
    try {
        foreach ($arm in $sequence) {
            foreach ($pair in 1..2) {
                $session=$null
                $phase='idle'
                $index++
                Invoke-SeriesSession $index $arm $screens[$index-1]
            }
        }
        $phase='compare'
        $ids=$stamps.current.ToArray()
        $reference=$stamps.reference.ToArray()
        python -B (Join-Path $PSScriptRoot 'host-timing.py') @ids --reference @reference *> (Join-Path $out 'comparison.log')
        $code=$LASTEXITCODE
        # stderr may arrive before buffered stdout on a failed gate.
        $reportName=Get-SeriesReportName (Get-Content -LiteralPath (Join-Path $out 'comparison.log') -TotalCount 13)
        $report=Join-Path $area "host/$($ids[0])/$reportName"
        $hash=[Native]::Hash($report)
        $result=Get-Content $report -Raw|ConvertFrom-Json
        if ($code -or $result.gates.status -cne 'passed' -or !$result.gates.relative -or
            $result.sha256 -cne $current -or $result.reference_sha256 -cne $prior -or
            ($result.runs -join ',') -cne ($ids -join ',') -or ($result.reference -join ',') -cne ($reference -join ',') -or
            $result.summary.count -ne 160) {throw 'host timing gates did not pass'}
        Write-SeriesReceipt 'result.json' @{status='timing-passed';sessions=8;report=$reportName;sha256=$hash;review_resources=$true}
        Write-Host 'Timing gates passed. Check the separate retirement trends.'
    } catch {
        Write-SeriesReceipt 'failure.json' @{status='failed';index=$index;phase=$phase;session=$session}
        throw
    }
} finally {
    foreach ($image in $images.Values) {$image.lease.Dispose()}
}

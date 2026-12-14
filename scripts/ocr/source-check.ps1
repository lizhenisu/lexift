#Requires -Version 7.4
[CmdletBinding()]
param([switch]$Desktop)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'source.ps1')
& (Join-Path $PSScriptRoot 'freeze.ps1')
if (-not $Desktop) {return}
$repo=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$binary=Join-Path $repo 'target/platform-check/release/examples/freeze.exe'
$rel="target/m9/ocr/source-$([DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ'))"
$dir=Join-Path $repo $rel
New-Item -ItemType Directory -Path $dir | Out-Null
Write-Host "Evidence $rel"
$source=$null
$data=[ordered]@{hash=(Get-FileHash -LiteralPath $binary).Hash; complete=$false; runs=@()}
try {
    $source=Start-OcrSource -Dpi 120
    foreach ($dpi in 120,96,120){
        if ($source.Current.Dpi -ne $dpi){Set-OcrSourceForeground $source -Dpi $dpi}
        $messages=@(& $binary --verify-ocr-source $source.Argument 2>&1 | ForEach-Object {$_.ToString()})
        $status=$LASTEXITCODE
        if ($messages -cnotmatch '^(passed|failed) [A-Za-z0-9 _=-]+$') {throw 'unexpected diagnostic'}
        $data.runs+=@([ordered]@{dpi=$dpi;messages=$messages;status=$status})
        $messages|Write-Host
        if ($status -ne 0 -or $messages.Count -ne 2){throw 'source verification failed'}
    }
    Stop-OcrSource $source
    $data.complete=$true
} finally {
    $data | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $dir 'result.json')
    if($null -ne $source){Stop-OcrSource $source}
}

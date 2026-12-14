#Requires -Version 7.4
[CmdletBinding()]
param([switch]$Desktop)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$repo=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$relative="target/m9/ocr/freeze-$([DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ'))"
$dir=Join-Path $repo $relative
New-Item -ItemType Directory -Path $dir | Out-Null
Write-Host "Evidence $relative"
Push-Location $repo
try {
    cargo build --locked --offline --release -p lexift-platform --features native-tests --example freeze --target-dir target/platform-check
    if ($LASTEXITCODE -ne 0) {throw 'controlled freeze build failed'}
    $exe=Join-Path $repo 'target/platform-check/release/examples/freeze.exe'
    $result=[ordered]@{hash=(Get-FileHash -LiteralPath $exe).Hash; desktop=$Desktop.IsPresent}
    if ($Desktop) {
        $messages=@(& $exe --opaque-test-windows 2>&1 | ForEach-Object {$_.ToString()})
        $status=$LASTEXITCODE
        if ($messages -cnotmatch '^(passed|failed) [A-Za-z0-9 _=-]+$') {throw 'unexpected diagnostic'}
        $result.messages=$messages
        $result.exit=$status
        $messages | Write-Host
    }
    $result | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $dir 'result.json')
    if ($Desktop -and ($status -ne 0 -or $messages.Count -lt 3)) {throw 'controlled freeze failed'}
} finally {Pop-Location}

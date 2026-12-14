#Requires -Version 7.4
# The reference engine, labels and models live only in the new target tree.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{32}$')][string]$Run,
    [Parameter(Mandatory)][string]$LegacyOcr
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repo=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$work=Join-Path $repo "target/m9/ocr/$Run"
$reference=Join-Path $work 'reference'
$oldSources=@{
    'inference.rs'='481964A59C949EA247D8E68B3D77F259B7C27EC2EA1EF468E37A5A9B28294153'
    'model_policy.rs'='858EB2A6B1AFFF447E09C8431C854E7DECCC5B8343298D7BE2254F2139EB545E'
    'tiles.rs'='7A48FF36BAC44A7B8B969D7420288F06911ABE80CD8B5189E9E152442F597D7C'
    'recognition.rs'='A955252C72A5C28107015E8A97061B9B80A07B5CEFB4602165B620A3D5323BD6'
    'assets.json'='B610C5AF65B785A9A49A7D6EB7E82408E9FED94EF1B3639005585FB10D93D9AE'
    'korean-assets.json'='53A94AEC6076BDE9A655520B3D89710308F81AAA0E5CA35B4AFE92F1A7DDBCF1'
    'calibration.json'='E6560A65C2FB33D7E54A79A3A31A0C707986E4BFB17CE175655D635167C94E2E'
}
New-Item -ItemType Directory -Path $reference | Out-Null
foreach($entry in $oldSources.GetEnumerator()) {
    $body=[IO.File]::ReadAllText((Join-Path $LegacyOcr $entry.Key)).Replace("`r`n","`n")
    $digest=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($body)))
    if ($digest -ne $entry.Value) {throw 'unexpected legacy revision'}
    [IO.File]::WriteAllText((Join-Path $reference $entry.Key),$body)
}
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'reference.rs') -Destination (Join-Path $reference 'main.rs')
Copy-Item -LiteralPath (Join-Path $repo 'crates/ocr/src/acceptance/metrics.rs') -Destination $reference
$manifest=Join-Path $reference 'Cargo.toml'
@'
[package]
name = "ocr-legacy-comparison"
version = "0.0.0"
edition = "2024"
publish = false
[[bin]]
name = "ocr-legacy-comparison"
path = "main.rs"
[workspace]
[dependencies]
image = { version = "=0.25.10", default-features = false, features = ["png"] }
ort = { version = "=2.0.0-rc.10", default-features = false, features = ["std","load-dynamic"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
'@ | Set-Content -LiteralPath $manifest -Encoding utf8
$target=Join-Path $repo 'target/m9/reference-build'
cargo build --manifest-path $manifest --offline --release --target-dir $target
if ($LASTEXITCODE -ne 0) { throw 'reference engine build failed' }
foreach ($name in 'assets.json','korean-assets.json') {
    $bundle=Get-Content -Raw -LiteralPath (Join-Path $reference $name) | ConvertFrom-Json
    $path=Join-Path $work "models/$($bundle.version)"
    $items=@(Get-ChildItem -LiteralPath $path -Force)
    if ($items.Count -ne $bundle.files.Count -or ((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'unexpected model directory' }
    foreach ($expected in $bundle.files) {
        $file=Get-Item -LiteralPath (Join-Path $path $expected.name)
        if (($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $file.Length -ne $expected.bytes -or (Get-FileHash -LiteralPath $file.FullName).Hash -ne $expected.sha256) { throw 'invalid comparator resource' }
    }
}
& (Join-Path $target 'release/ocr-legacy-comparison.exe')
if ($LASTEXITCODE -ne 0) { throw 'reference engine failed' }
function Read-Metric([string]$tag){Get-Content -Raw -LiteralPath (Join-Path $work "$tag.json")|ConvertFrom-Json}
$old=Read-Metric 'reference'
$new=Read-Metric 'next'
if ($old.cases.Count -ne 57 -or $new.cases.Count -ne 57) {throw 'incomplete holdout'}
for ($i=0;$i -lt 57;$i++){
    if ($new.cases[$i].fixture -ne $old.cases[$i].fixture -or $new.cases[$i].chars -ne $old.cases[$i].chars -or $new.cases[$i].edits -gt $old.cases[$i].edits) {
        throw 'individual holdout regression'
    }
}
$prior=Read-Metric 'reference-times'
$now=Read-Metric 'benchmark'
if ($prior.Count -ne 6 -or $now.Count -ne 6) {throw 'incomplete timed layouts'}
for ($i=0;$i -lt 6;$i++) {
    if ($prior[$i].id -ne $now[$i].id -or $now[$i].edits -gt $prior[$i].edits -or $now[$i].rows -ne $now[$i].expected_rows) {throw 'layout regression'}
    Write-Host "$($now[$i].id) old_us=$($prior[$i].warm_median_us) next_us=$($now[$i].warm_median_us) old_edits=$($prior[$i].edits) next_edits=$($now[$i].edits)"
}
Write-Host "Compared 57 held-out images and 6 repeated layouts. Edits $($old.groups.all.edits) / $($new.groups.all.edits)"

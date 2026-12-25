#Requires -Version 7.4
[CmdletBinding()]
param(
    [ValidateSet('Unit','Models','Public','Accuracy','Seams','Performance','Stress','Endurance','Cold','Threads','Spinning','Crops','All')][string]$Mode='Unit',
    [string]$ArchiveDirectory,
    [switch]$ReviewSet,
    [string]$Python='python',
    [ValidateSet(50,200)][int]$Cycles=50
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if ($ReviewSet -and $Mode -ne 'Crops'){throw 'use a separate crop review process'}
$repo=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$previousInputs=$env:LEXIFT_OCR_TEST_INPUTS
$prior=$env:LEXIFT_OCR_CASE
$priorCycles=$env:LEXIFT_OCR_STRESS
$env:LEXIFT_OCR_STRESS=[string]$Cycles
$env:LEXIFT_OCR_CASE=[guid]::NewGuid().ToString('N')
$relative="target/m9/ocr/$($env:LEXIFT_OCR_CASE)"
$dir=Join-Path $repo $relative
New-Item -ItemType Directory -Path $dir | Out-Null
Write-Host "Evidence $relative"
function Get-OcrTestInputs {
    # Include all source modules and embedded catalog data. Use relative
    # names in a deterministic order, regardless of checkout location.
    $files=[Collections.Generic.List[string]]::new()
    foreach($file in 'Cargo.toml','Cargo.lock','crates/ocr/Cargo.toml'){
        $files.Add($file)
    }
    foreach($item in Get-ChildItem -LiteralPath (Join-Path $repo 'crates/ocr/src') -Recurse -Force){
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'linked OCR source'}
        if ($item.PSIsContainer){continue}
        $relativeName=[IO.Path]::GetRelativePath($repo,$item.FullName).Replace('\','/')
        if ($relativeName -cnotmatch '^crates/ocr/src/[A-Za-z0-9_./-]+$'){throw 'unexpected OCR source'}
        $files.Add($relativeName)
    }
    $files.Sort([StringComparer]::Ordinal)
    $items=foreach($file in $files) {
        $path=Join-Path $repo $file
        if ((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'linked build input'}
        $file+' '+(Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash
    }
    $bytes=[Text.Encoding]::UTF8.GetBytes($items -join [char]10)
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
}

function Get-OcrTestProgram {
    $candidate=@(cargo test --locked --offline --release -p lexift-ocr --lib --target-dir target/m9/review-build --no-run --message-format=json 2>&1 | ForEach-Object {
        $line=$_.ToString()
        if (!$line.StartsWith('{')){return}
        $msg=$line|ConvertFrom-Json -Depth 32
        if ($msg.reason -eq 'compiler-artifact' -and $msg.target.name -ceq 'lexift_ocr' -and $msg.executable){
            $msg.executable
        }
    })
    if ($LASTEXITCODE -or $candidate.Count -ne 1){throw 'expected a single OCR test binary'}
    $binary=[IO.Path]::GetFullPath($candidate[0])
    $name=[IO.Path]::GetRelativePath($repo,$binary).Replace('\','/')
    if ($name -cnotmatch '^target/m9/review-build/release/(?:deps/|build/lexift-ocr/[a-f0-9]{16}/out/)lexift_ocr-[a-f0-9]{16}\.exe$'){
        throw 'test binary outside the controlled directory'
    }
    $path=$repo
    foreach($part in $name.Split('/')){
        $path=Join-Path $path $part
        if ((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'linked OCR binary'}
    }
    $binary
}

function Invoke-Case([string]$name) {
    if ((Get-FileHash -LiteralPath $program).Hash -cne $hostHash -or (Get-OcrTestInputs) -cne $expectedInputs){
        throw 'OCR test inputs changed'
    }
    $arguments=@()
    if ($name -ne 'unit') { $arguments+=@('--ignored','--exact',"acceptance::$name",'--nocapture') }
    $arguments+='--test-threads=1'
    $rows = [Collections.Generic.List[string]]::new()
    & $program @arguments 2>&1 | ForEach-Object {
        $line=$_.ToString()
        if ($line -cmatch '^(test (?:result:|[A-Za-z_]+::)|verified |Error: [A-Za-z]+$|running [0-9]+ tests?$|FAILED$)' -and $line -notmatch '[\\/]|[A-Za-z]:\\') {
            $rows.Add($line)
            Write-Host $line
        } elseif ($line -cmatch '\(exit code: (0x[0-9a-fA-F]{8}), ([A-Z_]+)\)$') {
            $rows.Add("exit=$($Matches[1]) $($Matches[2])")
            Write-Host $rows[$rows.Count-1]
        } elseif ($line -cmatch '^error') {
            Write-Host ($line.Replace($env:USERPROFILE,'~'))
        }
    }
    $status=$LASTEXITCODE
    if ((Get-FileHash -LiteralPath $program).Hash -cne $hostHash -or (Get-OcrTestInputs) -cne $expectedInputs){
        throw 'OCR test inputs changed during execution'
    }
    $rows.Add("status=$status")
    [IO.File]::WriteAllLines((Join-Path $dir "$name.log"),$rows)
    if ($status -ne 0 -or -not ($rows -match '^test result: ok. [1-9]')) { throw "OCR case failed $name" }
}
Push-Location $repo
try {
    $expectedInputs=Get-OcrTestInputs
    $env:LEXIFT_OCR_TEST_INPUTS=$expectedInputs
    $program=Get-OcrTestProgram
    $hostHash=(Get-FileHash -LiteralPath $program).Hash
    Invoke-Case 'build_identity'
    $proof=Get-Content -Raw -LiteralPath (Join-Path $dir 'build.json') | ConvertFrom-Json
    if($proof.case -cne $env:LEXIFT_OCR_CASE -or $proof.inputs -cne $expectedInputs -or $proof.host -cne $hostHash){
        throw 'wrong OCR test binary'
    }
    if ($Mode -in 'Unit','All') {
        Invoke-Case 'unit'
        if ($IsWindows) {
            $control=Join-Path $dir 'guard/control'
            $root=Join-Path $dir 'guard/ocr'
            $link=Join-Path $root 'v1'
            New-Item -ItemType Directory -Path $control,$root | Out-Null
            [IO.File]::WriteAllText((Join-Path $control 'det.onnx'),'sentinel')
            New-Item -ItemType Junction -Path $link -Target $control | Out-Null
            try { Invoke-Case 'junction' }
            finally {
                $fixture=Get-Item -LiteralPath $link -Force
                if ($fixture.LinkType -ne 'Junction' -or $fixture.Target -ne $control) {
                    throw 'unexpected fixture redirection'
                }
                [IO.Directory]::Delete($link,$false)
            }
        }
    }
    if ($Mode -in 'Models','Accuracy','Seams','Performance','Stress','Endurance','Cold','Threads','Spinning','Crops','All') {
        if (-not $ArchiveDirectory) {throw 'pass the verified archive directory explicitly'}
        $packages=Join-Path $dir 'packages'
        New-Item -ItemType Directory -Path $packages | Out-Null
        foreach ($file in 'assets.json','korean-assets.json') {
            $catalog=Get-Content -Raw -Encoding utf8 "crates/ocr/src/$file" | ConvertFrom-Json
            $source=Join-Path $ArchiveDirectory ([IO.Path]::GetFileName($catalog.url))
            if ((Get-Item -LiteralPath $source).Length -ne $catalog.bytes -or (Get-FileHash -LiteralPath $source).Hash -ne $catalog.sha256) {
                throw 'local fixture did not match the built-in catalog'
            }
            Copy-Item -LiteralPath $source -Destination $packages
        }
        & $Python -I -B (Join-Path $PSScriptRoot 'generate.py') (Join-Path $dir 'corpus')
        if ($LASTEXITCODE -ne 0) { throw 'could not generate synthetic OCR fixtures' }
        if ($Mode -eq 'Cold'){Invoke-Case 'cold_inspection'}
        if ($Mode -eq 'Endurance'){Invoke-Case 'endurance'}
        if ($Mode -eq 'Threads'){Invoke-Case 'thread_comparison'}
        if ($Mode -eq 'Spinning'){Invoke-Case 'spinning_comparison'}
        if ($Mode -eq 'Crops') {
            $split=if ($ReviewSet){'check'}else{'dev'}
            & $Python -I -B (Join-Path $PSScriptRoot 'line_cases.py') $env:LEXIFT_OCR_CASE $split
            if ($LASTEXITCODE) { throw 'independent crop fixtures' }
            if ($ReviewSet) {Invoke-Case 'crop_review'} else {Invoke-Case 'crop_diagnostics'}
        }
        if ($Mode -in 'Models','All') {
            Invoke-Case 'real_models'
            Invoke-Case 'retire_runtime'
        }
        if ($Mode -in 'Accuracy','All') { Invoke-Case 'corpus' }
        if ($Mode -in 'Seams','All') { Invoke-Case 'seams' }
        if ($Mode -in 'Performance','All') { Invoke-Case 'performance' }
        if ($Mode -in 'Stress','All') { Invoke-Case 'stress' }
    }
    if ($Mode -in 'Public','All') { Invoke-Case 'published_resources' }
} finally {
    Pop-Location
    $env:LEXIFT_OCR_TEST_INPUTS=$previousInputs
    $env:LEXIFT_OCR_CASE=$prior
    $env:LEXIFT_OCR_STRESS=$priorCycles
}

#Requires -Version 7.4
# Compose the GPUI Kit Windows manifest and our opt-in on a private copy.
# The audited Cargo output may be hard-linked into its fingerprint directory.
function New-LexiftWindowsImage {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$Original,
        [Parameter(Mandatory)][string]$Destination,
        [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$Expected
    )
    $ErrorActionPreference='Stop'
    $root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
    $target=Join-Path $root 'target'
    $folder=[IO.Path]::GetFullPath($Destination,$root)
    $source=[IO.Path]::GetFullPath($Original,$root)
    $app=Join-Path $folder 'lexift-next.exe'
    $proof=Join-Path $folder 'manifest-audit.json'
    $transcript=Join-Path $folder 'mt.log'
    # Require an existing local staging directory under target. Refuse a
    # redirect, name collision or in-place modification of the Cargo output.
    foreach($path in $source,$folder){
        if(!$path.StartsWith($target+'\',[StringComparison]::OrdinalIgnoreCase)){
            throw 'Use an image and a staging folder inside target'
        }
        for($cursor=$path;$cursor -ine $root;$cursor=[IO.Path]::GetDirectoryName($cursor)){
            if(([IO.File]::GetAttributes($cursor) -band [IO.FileAttributes]::ReparsePoint) -ne 0){
                throw 'Linked build path refused'
            }
        }
    }
    if(-not [IO.Directory]::Exists($folder) -or (Test-Path -LiteralPath $app) -or (Test-Path -LiteralPath $proof) -or
        (Test-Path -LiteralPath $transcript) -or
        ![IO.File]::Exists($source) -or (Get-FileHash -LiteralPath $source).Hash -ine $Expected){
        throw 'Missing image, changed input or occupied staging directory'
    }
    $sdk=Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
    $kits=@(Get-ChildItem -LiteralPath $sdk -Directory |
        Where-Object {$_.Name -match '^10\.0\.\d+\.\d+$' -and [IO.File]::Exists((Join-Path $_.FullName 'x64/mt.exe'))} |
        Sort-Object {[Version]$_.Name} -Descending)
    if(!$kits.Count){throw 'Install the Windows 10 or later SDK with the x64 manifest tool'}
    $tool=Join-Path $kits[0].FullName 'x64/mt.exe'
    $fragment=Join-Path $PSScriptRoot 'long-paths.xml'
    $check=Join-Path $root 'scripts/distribution/windows_manifest.py'
    [IO.File]::Copy($source,$app,$false)
    if((Get-FileHash -LiteralPath $app).Hash -ine $Expected){throw 'Unexpected staging copy'}
    & $tool -nologo "-inputresource:$source;#1" -manifest $fragment "-outputresource:$app;#1" *> $transcript
    if($LASTEXITCODE -ne 0){ throw 'Could not merge the Windows application manifest' }
    $report=python -I -B -X utf8 $check $source $app $Expected
    if($LASTEXITCODE -ne 0){throw 'Invalid manifest transformation'}
    $result=$report|ConvertFrom-Json -AsHashtable
    if($result.cargo_sha256 -ine $Expected -or $result.binary_sha256 -cne (Get-FileHash -LiteralPath $app).Hash -or
        (Get-FileHash -LiteralPath $source).Hash -ine $Expected -or $result.dpi -cne 'PerMonitorV2' -or
        $result.long_paths -ne $true -or $result.execution_level -cne 'asInvoker' -or $result.ui_access -ne $false){
        throw 'Windows image did not meet release requirements'
    }
    $result.tool_sha256=(Get-FileHash -LiteralPath $tool).Hash
    $result.fragment_sha256=(Get-FileHash -LiteralPath $fragment).Hash
    $result | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $proof -Encoding utf8NoBOM
    return $result
}

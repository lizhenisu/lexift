#Requires -Version 7.4
# Allocate a dedicated, unused pair for the cancellation test. Do not pass
# the directory reserved for manual credential entry to this script.
[CmdletBinding()]
param([Parameter(Mandatory)][ValidatePattern('^[A-F0-9]{64}$')][string]$Sha256)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
Add-Type -LiteralPath (Join-Path $PSScriptRoot 'EntryProbe.cs')
foreach ($submit in $false,$true) {
    $result=& (Join-Path $PSScriptRoot 'prepare-keys.ps1') -Sha256 $Sha256
    if ($result -cnotmatch '^Prepared (target/translation-keys/[a-f0-9]{32})$') {throw 'Setup failed'}
    $folder=Join-Path ([IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))) $Matches[1]
    Write-Output $result
    foreach($provider in 'DeepL','DeepSeek') {
        $file=Join-Path $folder "Lexift-Next-$provider.exe"
        $lock=[IO.File]::Open($file,'Open','Read','Read')
        try {
            if ((Get-FileHash -InputStream $lock).Hash -cne $Sha256){throw 'Unverified copy'}
            Write-Output ($provider+' '+[EntryProbe]::Run($file,$submit))
        } finally {$lock.Dispose()}
    }
}

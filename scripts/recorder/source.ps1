#Requires -Version 7.4
param([switch]$HostFixture,[switch]$Minimum,[switch]$FineLines,[switch]$Dense,[switch]$Effects,[string]$CardHash)
$ErrorActionPreference='Stop'
if ($env:LEXIFT_RECORDING_FIXTURE -ne 'controlled') {throw 'missing fixture guard'}
if ($Effects) {
    $card=Join-Path $PSScriptRoot 'EffectsCard.cs'
    if (!$HostFixture -or $Minimum -or $FineLines -or $Dense -or
        $CardHash -cnotmatch '^[A-F0-9]{64}$' -or (Get-FileHash -LiteralPath $card).Hash -cne $CardHash) {
        throw 'unexpected recording effects source'
    }
    Add-Type -Path $card -CompilerOptions '/unsafe'
    [Lexift.Recording.EffectsCard]::Run()
    return
}
if ($CardHash){throw 'unexpected source hash'}
Add-Type -Path (Join-Path $PSScriptRoot 'Surface.cs') -CompilerOptions '/unsafe'
[Lexift.Recording.Surface]::Run([bool]$HostFixture,[bool]$Minimum,[bool]$FineLines,[bool]$Dense)

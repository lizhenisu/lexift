#Requires -Version 7.4
# Parse and validate the guest harness without launching either product.
using namespace Lexift.Installation
[CmdletBinding()]
param()
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if(!$IsWindows -or ![Environment]::Is64BitProcess){throw 'requires x64 Windows'}
foreach($entry in Get-ChildItem -LiteralPath $PSScriptRoot -File){
    if($entry.Name -notmatch '\.ps1(?:\.in)?$'){continue}
    $errors=$tokens=$null
    [void][Management.Automation.Language.Parser]::ParseInput(
        [IO.File]::ReadAllText($entry.FullName),[ref]$tokens,[ref]$errors)
    if($errors.Count){throw "syntax $($entry.Name) $($errors[0].Extent.StartLineNumber)"}
}
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase,System.Drawing.Common
$parts=@('appearance/Desktop.cs','appearance/Pixels.cs','background/Entry.cs','tray/TrayProbe.cs',
    'installation/Native.cs','coexist/LegacyTray.cs','installation/Wizard.cs','installation/WizardFrame.cs',
    'coexist/guest/Removal.cs','coexist/guest/GuestShell.cs','coexist/guest/GuestCredential.cs',
    'coexist/guest/GuestStartupDenial.cs')|ForEach-Object {Join-Path $root $_}
Add-Type -Path $parts
. (Join-Path $PSScriptRoot 'removal.ps1')

function Test-Guard([string]$Name,[bool]$Allow,[scriptblock]$Change){
    $id='a'*64
    $Scenario='F'
    $binding=@{scenarios=@('F')}
    $KeepInstaller=$KeepProof=''
    $current=@{digest=$id.ToUpperInvariant()}
    $trusted=@{next=@{setup_sha256=$id;role='current';archived_m7=$false}}
    $ClearVerifiedSamples=$false
    . $Change
    $passed=$false
    try{Assert-RemovalAuthorization;$passed=$true}
    catch{
        if($_.Exception.Message -cnotin 'wrong interactive installer','missing independent retention proof',
                'purge flag on keep test'){throw}
    }
    if($passed -ne $Allow){throw "unexpected authorization $Name"}
}
$authorized={
    $Scenario='D'
    $binding.scenarios=@('D')
    $ClearVerifiedSamples=$true
    $KeepProof='b'*64
    $KeepInstaller=$id
}
Test-Guard 'keep' $true {}
Test-Guard 'keep with clearance' $false {$ClearVerifiedSamples=$true}
Test-Guard 'ordinary scenario' $false {$Scenario='A';$binding.scenarios=@('A')}
Test-Guard 'no clearance' $false {$Scenario='D';$binding.scenarios=@('D')}
Test-Guard 'bound request' $true $authorized
Test-Guard 'unrelated package' $false {. $authorized;$current.digest='0'*64}
Test-Guard 'archived version' $false {. $authorized;$trusted.next.archived_m7=$true}
Test-Guard 'wrong default package' $false {. $authorized;$KeepInstaller='f'*64}
Test-Guard 'missing proof' $false {. $authorized;$KeepProof=''}
Test-Guard 'shared medium' $false {. $authorized;$binding.scenarios=@('D','F')}
Test-Guard 'upgrade fixture' $false {. $authorized;$trusted.next.role='previous'}
Test-Guard 'unapproved' $false {. $authorized;$ClearVerifiedSamples=$false}

foreach($test in 'test_preflight.py','test_checkpoint.py','test_recheck.py'){
    python -I -B (Join-Path $PSScriptRoot $test)
    if($LASTEXITCODE){throw "failed $test"}
}
Write-Host 'Checked scripts, compiled native helpers and verified 12 synthetic authorization decisions.'

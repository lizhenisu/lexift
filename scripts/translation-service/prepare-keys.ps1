#Requires -Version 7.4
<#
.SYNOPSIS
    Prepare two offline, sign-in-scoped test key entry points. Never launches
    them, contacts a provider, lists credentials, or reads credential content.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('^[A-F0-9]{64}$')][string]$Sha256
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if(!$IsWindows -or ![Environment]::Is64BitProcess){ throw 'Requires x64 Windows' }
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$inputFile=Join-Path $root 'target/release/examples/translation_keys.exe'

function Confirm-LocalEntry([string]$Name,[bool]$Directory) {
    $item=Get-Item -LiteralPath $Name -Force
    # Cargo links the read-only example to its hashed build output. The
    # standalone entries must be distinct files with a freshly verified digest.
    $artifact=(!$Directory -and $Name -ceq $inputFile -and $item.LinkType -eq 'HardLink')
    if (($item.LinkType -and !$artifact) -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        [bool]$item.PSIsContainer -ne $Directory) {throw 'Unexpected object in entry path'}
}
foreach($part in '.','target','target/release','target/release/examples'){
    Confirm-LocalEntry (Join-Path $root $part) $true
}
Confirm-LocalEntry $inputFile $false
if ((Get-FileHash -LiteralPath $inputFile).Hash -cne $Sha256) {throw 'Review the built example first'}
$folder=Join-Path $root 'target/translation-keys'
if (!(Test-Path -LiteralPath $folder)) {[void][IO.Directory]::CreateDirectory($folder)}
Confirm-LocalEntry $folder $true
$id=[guid]::NewGuid().ToString('N')
$session=Join-Path $folder $id
if (Test-Path -LiteralPath $session) { throw 'Entry directory already exists' }
$owner=[Security.Principal.WindowsIdentity]::GetCurrent().User
$acl=[Security.AccessControl.DirectorySecurity]::new()
$acl.SetAccessRuleProtection($true,$false)
$acl.SetOwner($owner)
$acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new(
    $owner,'FullControl','ContainerInherit,ObjectInherit','None','Allow'))
[void][IO.FileSystemAclExtensions]::CreateDirectory($acl,$session)
Confirm-LocalEntry $session $true
foreach($provider in 'DeepL','DeepSeek'){
    $file=Join-Path $session "Lexift-Next-$provider.exe"
    [IO.File]::Copy($inputFile,$file,$false)
    Confirm-LocalEntry $file $false
    if ((Get-FileHash -LiteralPath $file).Hash -cne $Sha256) {throw 'Entry copy changed'}
}
foreach($path in $session,(Join-Path $session 'Lexift-Next-DeepL.exe'),(Join-Path $session 'Lexift-Next-DeepSeek.exe')){
    $access=Get-Acl -LiteralPath $path
    $rules=@($access.GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier]))
    if ($access.GetOwner([Security.Principal.SecurityIdentifier]) -ne $owner -or
        $rules.Count -ne 1 -or $rules[0].IdentityReference -ne $owner -or
        $rules[0].AccessControlType -ne 'Allow' -or
        $rules[0].FileSystemRights -ne 'FullControl') {throw 'Unexpected permissions'}
}
Write-Output "Prepared target/translation-keys/$id"

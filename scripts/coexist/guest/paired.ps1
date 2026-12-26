#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation
using namespace Lexift.Coexist
using namespace Lexift.TrayTest

<#
Only the lab controller launches this file after restoring the private Windows 11
checkpoint, verifying the optical medium and checking every package in the guest.
No commands are taken from uninstall entries. Never use on an existing desktop.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('A','B','C','D','F','H','L','M','N')][string]$Scenario,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{10}$')][string]$RunId,
    [Parameter(Mandatory)][ValidatePattern('^[A-F0-9]{64}$')][string]$ProofHash,
    [Parameter(Mandatory)][ValidatePattern('^[A-F0-9]{64}$')][string]$CatalogHash,
    [Parameter(Mandatory)][ValidatePattern('^[D-Z]:$')][string]$Volume,
    [switch]$ClearVerifiedSamples,
    [switch]$BriefReader,
    [string]$KeepProof,
    [string]$KeepInstaller
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if($BriefReader -and $Scenario -cne 'F'){throw 'reader only permitted for default retention'}
$signIn=$Scenario -cin 'L','M','N'
$interactive=$Scenario -cin 'F','D'
if($Scenario -cne 'D' -and ($ClearVerifiedSamples -or $KeepProof -or $KeepInstaller)){throw 'unexpected removal options'}
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../..'))
$identity=[Security.Principal.WindowsIdentity]::GetCurrent()
$local=[Environment]::GetFolderPath('LocalApplicationData','DoNotVerify')
$roaming=[Environment]::GetFolderPath('ApplicationData','DoNotVerify')
$programs=[Environment]::GetFolderPath('Programs','DoNotVerify')
$desktop=[Environment]::GetFolderPath('DesktopDirectory','DoNotVerify')
$optical=[IO.DriveInfo]::new($Volume+'\')
$runtime=Join-Path ($env:SystemDrive+'\') "LXQ-$RunId"
$baseUser=[IO.Path]::Combine($env:SystemDrive+'\','Users',"LxGuest-$RunId")
$sessionId=(Get-Process -Id $PID).SessionId
if (!$IsWindows -or ![Environment]::Is64BitProcess -or ![Environment]::UserInteractive -or
    $env:COMPUTERNAME -ine "LX$RunId" -or $env:USERNAME -cne "LxGuest-$RunId" -or
    $env:USERPROFILE -ine $baseUser -or $local -ine "$baseUser\AppData\Local" -or
    $roaming -ine "$baseUser\AppData\Roaming" -or $env:LOCALAPPDATA -ine $local -or
    $desktop -ine "$baseUser\Desktop" -or $programs -ine "$roaming\Microsoft\Windows\Start Menu\Programs" -or
    $PSHOME -ine "$runtime\sh" -or $root.TrimEnd('\') -ine "$local\QA-$RunId-$Scenario" -or
    $identity.Groups.Value -contains 'S-1-5-32-544' -or $identity.Groups.Value -notcontains 'S-1-5-32-545' -or
    $sessionId -lt 1 -or !@(Get-Process explorer | Where-Object SessionId -eq $sessionId).Count -or
    (Get-CimInstance Win32_ComputerSystem).Model -ine 'Virtual Machine' -or
    [Environment]::OSVersion.Version.Build -ne 26200 -or
    $optical.DriveType -ne 'CDRom' -or $optical.VolumeLabel -cne 'LEXIFTQA' -or
    @(Get-CimInstance Win32_NetworkAdapter | Where-Object {$_.PhysicalAdapter -or $_.NetEnabled}).Count -or
    @(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=4').Count){throw 'dedicated lab required'}
foreach($name in 'vmicrdv','vmicguestinterface'){
    $svc=Get-Service -Name $name
    if($svc.Status -ne 'Stopped' -or $svc.StartType -ne 'Disabled'){throw 'guest sharing'}
}
$proof=Join-Path $root 'local-proof.json'
$catalog=Join-Path ($Volume+'\') 'files.json'
foreach ($path in $proof,$root,$programs,$desktop) {
    for ($part=Get-Item -LiteralPath $path -Force; $part; $part=$(if($part -is [IO.FileInfo]){$part.Directory}else{$part.Parent})){
        if ($part.Attributes -band 1024){throw 'guest path redirection'}
    }
}
if ((Get-FileHash -LiteralPath $catalog).Hash -cne $CatalogHash -or
    (Get-FileHash -LiteralPath $proof).Hash -cne $ProofHash -or
    (Get-FileHash -LiteralPath (Join-Path ($Volume+'\') 'target/proof.json')).Hash -cne $ProofHash){throw 'receipt'}
$binding=Get-Content -LiteralPath $catalog -Raw | ConvertFrom-Json
$trusted=Get-Content -LiteralPath $proof -Raw | ConvertFrom-Json
if ($binding.run -cne $RunId -or $Scenario -cnotin $binding.scenarios -or
    !$trusted.expected_payloads -or !$trusted.next.record_digest_checked -or
    !$trusted.upgrade_fixture.record_digest_checked -or $trusted.legacy.tag -cne 'v0.0.1-rc.18' -or
    $trusted.legacy.setup_sha256 -cne '711a19d9f8770a9c4c83baebb428782572c052dd736467f03d50250eac169de9'){
    throw 'wrong packages'
}
foreach ($entry in $binding.files) {
    if ($entry.name -notmatch '^(?:Cargo\.toml|(?:scripts|target|tools)/[a-z0-9_./-]+)$' -or $entry.name.Contains('..')){throw 'path'}
    if ($entry.name.StartsWith('tools/')){continue}
    $item=Get-Item -LiteralPath (Join-Path $root $entry.name) -Force
    if ($item.PSIsContainer -or $item.LinkType -or ($item.Attributes -band 1024) -or
        (Get-FileHash -LiteralPath $item.FullName).Hash -cne $entry.sha256){throw 'changed input'}
}
$noteFiles=@('scripts/coexist/guest/GuestNotepad.cs','scripts/coexist/guest/notepad.ps1')
$notePlan=@($binding.files | Where-Object {$_.name -cin $noteFiles})
$noteProbe=$notePlan.Count -gt 0
if ($noteProbe -and (($binding.scenarios -join '') -cne 'A' -or $Scenario -cne 'A' -or
    $notePlan.Count -ne 2 -or @($notePlan.name|Sort-Object -Unique).Count -ne 2)) {
    throw 'unexpected editor test'
}
$evidence=Join-Path $root 'target/pair'
if(Test-Path -LiteralPath $evidence){throw 'existing test'}
[void](New-Item -ItemType Directory -Path $evidence)
$stage='helpers'
$order=if($Scenario -eq 'B'){'next-first'}else{'old-first'}
$failed=$true
$source=$app=$legacy=$previous=$cursor=$null
$exitStatus=$null
try {
    Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase,System.Drawing.Common
    $parts=@('appearance/Desktop.cs','appearance/Pixels.cs','background/Entry.cs','tray/TrayProbe.cs',
        'installation/Native.cs','coexist/LegacyTray.cs') | ForEach-Object {Join-Path $root "scripts/$_"}
    if($interactive){
        $parts+=@('installation/Wizard.cs','installation/WizardFrame.cs','coexist/guest/Removal.cs') | ForEach-Object {Join-Path $root "scripts/$_"}
    }
    if($Scenario -ceq 'H'){
        $parts+=Join-Path $root 'scripts/coexist/guest/GuestShell.cs'
    }
    if($signIn){
        $parts+=Join-Path $root 'scripts/coexist/guest/GuestCredential.cs'
        $parts+=Join-Path $root 'scripts/coexist/guest/GuestStartupDenial.cs'
    }
    if($noteProbe){$parts+=Join-Path $PSScriptRoot 'GuestNotepad.cs'}
    Add-Type -Path $parts
    if($noteProbe){. (Join-Path $PSScriptRoot 'notepad.ps1')}
    foreach($unit in 'appearance/automation','background/fixture','tray/notification','coexist/legacy',
            'installation/guards','installation/packages','installation/app','coexist/guest/paired-files',
            'coexist/guest/paired-desktop','coexist/guest/paired-sequence'){
        . (Join-Path $root "scripts/$unit.ps1")
    }
    $stage='pairing'
    $installRoot=Join-Path $local 'Programs\Lexift Next'
    $installedExe=Join-Path $installRoot 'lexift-next.exe'
    $uninstaller=Join-Path $installRoot 'Uninstall.exe'
    $knownFiles=@('lexift-next.exe','Uninstall.exe','LICENSE.txt','THIRD-PARTY-NOTICES.txt')
    $profileRoot=Join-Path $local 'LexiftNext'
    $programLink=Join-Path $programs 'Lexift Next.lnk'
    $desktopLink=Join-Path $desktop 'Lexift Next.lnk'
    $startupCommand='"' + $installedExe + '" --background'
    $configuration=Join-Path $profileRoot 'config.toml'
    $nextHistory=Join-Path $profileRoot 'recent.sqlite3'
    $oldDirectory=Join-Path $local 'Lexift'
    $oldExe=Join-Path $oldDirectory 'lexift.exe'
    $oldUninstaller=Join-Path $oldDirectory 'uninstall.exe'
    $oldConfig=Join-Path $roaming 'Lexift\config.toml'
    $oldDesktop=Join-Path $desktop 'Lexift.lnk'
    $setupPath=Resolve-BuildFile (Join-Path $root $binding.legacy)
    $legacySetupId=[Native]::Inspect($setupPath,$false)
    $legacyDigest=$trusted.legacy.setup_sha256.ToUpperInvariant()
    $version=Get-LexiftBuildVersion
    $current=Read-Package (Resolve-BuildFile (Join-Path $root $binding.current)) $version
    $earlier=Read-Package (Resolve-BuildFile (Join-Path $root $binding.previous)) '0.1.0-alpha.0'
    if ([Native]::Hash($setupPath) -cne $legacyDigest -or
        $current.digest -ine $trusted.next.setup_sha256 -or $earlier.digest -ine $trusted.upgrade_fixture.setup_sha256 -or
        [semver]$version -le [semver]$earlier.spec.version){throw 'artifact identity'}
    $stage='blank'
    $locale='en'
    $shortcut='Alt+Space'
    $settingsTitle='Lexift Next · Settings'
    $ledger=Join-Path $evidence 'checkpoints.jsonl'
    $app=$legacy=$installed=$oldFiles=$null
    $legacyHost=$trayHost=$trayOpened=[IntPtr]::Zero
    $legacyKey=$false
    $lastTree=@{}
    $uiaCache=New-Cache
    $previous=[Desktop]::UsePhysicalCoordinates()
    $cursor=[Desktop]::Cursor()
    if($Scenario -cnotin 'M','N'){
        Assert-EmptyState
        Assert-FreePairKeys
    }
    Assert-NoLegacy
    foreach($role in $oldDirectory,(Join-Path $roaming 'Lexift'),(Join-Path $local 'Programs\Lexift')){
        if([Native]::Inspect($role,$true)){throw 'unexpected old directory'}
    }
    $oldState=Get-OldState
    $source=[Source]::new()
    if($Scenario -cne 'M'){Set-TestFocus}
    if($signIn){
        . (Join-Path $root 'scripts/installation/fixtures.ps1')
        . (Join-Path $PSScriptRoot 'signin.ps1')
        Invoke-SignInPhase
    }else{
        if($interactive){
            . (Join-Path $PSScriptRoot 'removal.ps1')
            Invoke-RemovalWizard
        }else{Invoke-PairedCase}
        $stage='ledger'
        Confirm-PairedLedger
    }
    $failed=$false
} catch {
    $sites=@($_.ScriptStackTrace -split '\r?\n' | ForEach-Object {
        if ($_ -match '([a-zA-Z0-9_-]+\.ps1): (?:line |行 )?(\d+)'){ "$($Matches[1])@$($Matches[2])" }
    })
    $problem=@{status='failed';test=$stage;line=$_.InvocationInfo.ScriptLineNumber;sites=$sites
        error=$_.Exception.GetBaseException().GetType().Name;last_installer_exit=$exitStatus}
    if ($_.Exception.Message -cmatch '^[a-zA-Z0-9-]+(?: [a-zA-Z0-9-]+){0,9}$'){$problem.reason=$_.Exception.Message}
    [IO.File]::WriteAllText((Join-Path $evidence 'result.json'),($problem|ConvertTo-Json -Depth 4 -Compress))
} finally {
    if($app){$app.Dispose()}
    if($legacy){$legacy.Dispose()}
    if($source){$source.Dispose()}
    if($cursor){[Desktop]::Move($cursor.X,$cursor.Y)}
    if($null -ne $previous){[Desktop]::RestoreCoordinates($previous)}
}
if($failed){exit 1}
Write-Record 'result.json' @{status='passed';case=$Scenario;verified=$true;proof=$ProofHash}

# Three verified sign-ins with one dedicated ordinary account.
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Coexist
using namespace Lexift.Installation
using namespace Lexift.TrayTest

function Measure-InstalledState {
    $items=@($installed.root,$installed.start,$installed.desktop)
    foreach($file in $knownFiles){
        $items+=$installed[$file].id
        $items+=$installed[$file].digest
    }
    return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData(
        [Text.Encoding]::ASCII.GetBytes(($items -join '|'))))
}

function Use-LoginDirectory([string]$Destination){
    $script:installRoot=$Destination
    $script:installedExe=Join-Path $installRoot 'lexift-next.exe'
    $script:uninstaller=Join-Path $installRoot 'Uninstall.exe'
    $script:startupCommand='"' + $installedExe + '" --background'
}

function Invoke-SignInUpgrade([string]$RunId) {
    # The migration harness uses a fixed-format, independent 32-character
    # destination identity, kept separate from the account selector.
    . (Join-Path $root 'scripts/installation/migration.ps1')
    $Extended=$true
    $PreflightOnly=$false
    $programHome=Join-Path $local 'Programs'
    $programIdentity=[Native]::Inspect($programHome,$true)
    $sentinelName="Lexift-test-$RunId.txt"
    $rejectionPassed=$false
    $script:stage='reject-login-path'
    $blocked=New-MoveSlot $true
    Invoke-MoveStep Reject
    Assert-Installed $earlier $true
    Assert-StartupValue $true
    Assert-MoveSlot $blocked 'Blocked'
    Assert-Profile
    $rejectionPassed=$true
    $script:stage='upgrade-login-path'
    $targetSlot=New-MoveSlot $false
    if($targetSlot.path -cne $Destination){throw 'wrong upgrade target'}
    Invoke-MoveStep Migrate
    Use-LoginDirectory $Destination
    $script:installed=Get-InstallProof $current $true
    Assert-MoveSlot $targetSlot 'Installed'
    Assert-MoveSlot $blocked 'Blocked'
    Assert-StartupValue $true
    Assert-Profile
    if([Native]::Inspect($defaultRoot,$true)){throw 'previous program remains'}
}

function Start-SignInCheck([string]$Destination) {
    $script:stage='previous-installation'
    Assert-EmptyState
    $wasEmpty=$true
    Assert-NoLegacy
    Assert-FreePairKeys
    $parent=[IO.Path]::GetDirectoryName($Destination)
    if([Native]::Inspect($parent,$true)){throw 'unexpected login directory'}
    $defaultRoot=$installRoot
    Invoke-Package $earlier -DesktopShortcut
    $script:installed=Get-InstallProof $earlier $true
    Assert-StartupValue $false
    $script:profileNames=@('config.toml','recent.sqlite3')
    $script:startMs=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $script:stage='prepare-preferences'
    Start-InstalledApp
    Stop-InstalledApp
    $script:saved=Get-ProfileProof
    [GuestCredential]::Create($RunId)
    Write-Step 'login-before' @{preferences=$true;history=$true;sample=$true;enabled=$true}
    Invoke-SignInUpgrade $migrationId
    Assert-ProcessState
    [GuestCredential]::Verify($RunId)
    Write-Step 'login-ready' @{identity=(Measure-InstalledState);sample=$true;upgraded=$true;startup=$true;retired=$true}
}

function Test-StartupDenial {
    # This test is confined to a disposable local account on the bound guest.
    if($Scenario -cne 'M' -or $RunId -cnotmatch '^[a-f0-9]{10}$' -or
       $env:COMPUTERNAME -ine "LX$RunId" -or $env:USERNAME -cne "LxGuest-$RunId" -or
       ($binding.scenarios -join '') -cne 'LMN' -or $PSHOME -ine "$runtime\sh" -or
       $root.TrimEnd('\') -ine "$local\QA-$RunId-M" -or $optical.VolumeLabel -cne 'LEXIFTQA' -or
       $optical.DriveType -ne 'CDRom' -or $identity.Groups.Value -contains 'S-1-5-32-544' -or
       $app.HasExited -or $app.MainModule.FileName -ine $installedExe -or $app.SessionId -ne $sessionId){
        throw 'dedicated account only'
    }
    $script:stage='deny-startup-change'
    Assert-StartupValue $true
    Assert-Window
    $lease=[GuestStartupDenial]::Begin($RunId)
    try{
        Assert-StartupValue $true
        $script:stage='verify-denied-startup'
        Invoke-Control $settings 'startup'
        $feedback=Wait-Controls $settings @('app-feedback')
        if($feedback['app-feedback'].name -cne "Couldn’t change startup. Check permissions and try again."){
            throw 'unexpected failure feedback'
        }
        Wait-StartupControl $true
        Assert-StartupValue $true
        Write-Step 'denied-feedback' @{blocked=$true;retained=$true;feedback=$true}
    }finally{
        $lease.Dispose()
    }
    Write-Step 'startup-denied' @{blocked=$true;retained=$true;feedback=$true;restored=$true}
}

function Test-BackgroundSignIn {
    $script:stage='verify-background'
    $started=@(Get-Process -Name lexift-next -ErrorAction SilentlyContinue)
    if($started.Count -ne 1){throw 'single login process required'}
    $script:app=$started[0]
    if($app.SafeHandle.IsInvalid -or $app.HasExited -or $app.MainModule.FileName -ine $installedExe -or
        $app.SessionId -ne $sessionId -or $app.StartTime -ge [Diagnostics.Process]::GetCurrentProcess().StartTime){
        throw 'unexpected startup identity'
    }
    $command=(Get-CimInstance Win32_Process -Filter "ProcessId=$($app.Id)").CommandLine
    if($command -cne $startupCommand -or ![GuestCredential]::BackgroundOnly($app.Id) -or
        [Source]::Free(1,32)){throw 'wrong startup state'}
    Assert-ProcessState $app.Id
    $script:trayHost=[TrayProbe]::Host($app.Id)
    if(!$trayHost -or [TrayProbe]::Registered($app.Id,$trayHost).Width -le 0){throw 'missing startup notification'}
    Write-Step 'automatic-start' @{command=$true;single=$true;tray=$true;silent=$true;keys=$true}
    $script:stage='exercise-startup'
    Test-PairPanel
    Invoke-CurrentTray 'app.settings'
    $script:stage='disable-login'
    Invoke-Control $settings 'nav-appearance'
    [void](Wait-Controls $settings @('theme-dark','accent-teal') @('theme-dark','accent-teal'))
    Invoke-Control $settings 'nav-general'
    Wait-StartupControl $true
    Test-StartupDenial
    $script:stage='retry-disable-login'
    Invoke-Control $settings 'startup'
    Wait-StartupControl $false
    Assert-StartupValue $false
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Invoke-CurrentTray 'app.quit'
    Assert-ProcessState
    Assert-FreePairKeys
    Assert-StartupValue $false
    Assert-Installed $current $true
    [GuestCredential]::Verify($RunId)
    Write-Step 'login-disabled' @{restored=$true;panel=$true;tray=$true;disabled=$true;sample=$true}
}

function Invoke-SignInPhase {
    if($Scenario -cnotin 'L','M','N' -or ($binding.scenarios -join '') -cne 'LMN' -or
        $env:USERNAME -cne "LxGuest-$RunId" -or $env:COMPUTERNAME -ine "LX$RunId"){
        throw 'dedicated login media required'
    }
    $migrationId=($RunId*4).Substring(0,32)
    $destination=[Native]::MoveFixture($migrationId,$false)
    if($Scenario -ceq 'L'){Start-SignInCheck $destination;return}
    if([Native]::Inspect($installRoot,$true)){throw 'unexpected default location'}
    Use-LoginDirectory $destination
    $script:stage='revalidate-installed-program'
    $script:installed=Get-InstallProof $current $true
    [GuestCredential]::Verify($RunId)
    Write-Step 'login-installed' @{identity=(Measure-InstalledState);sample=$true}
    if($Scenario -ceq 'M'){
        Assert-StartupValue $true
        Test-BackgroundSignIn
        return
    }
    $script:stage='revalidate-disabled'
    Assert-StartupValue $false
    Assert-FreePairKeys
    Assert-ProcessState
    $before=Get-NextFiles
    Invoke-Removal
    Assert-StartupValue $false
    Assert-OldState
    Assert-ProcessState
    if((Get-NextFiles) -cne $before){throw 'changed retained login data'}
    [GuestCredential]::Verify($RunId)
    Write-Step 'login-retired' @{disabled=$true;no_app=$true;uninstalled=$true;retained=$true;sample=$true}
}

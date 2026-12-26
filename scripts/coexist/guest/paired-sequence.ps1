# All three scenarios require a new restored checkpoint and separate ledgers.
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation
using namespace Lexift.Coexist
using namespace Lexift.TrayTest

function Confirm-BothActive {
    Assert-LegacyFiles
    Assert-OldRunning
    Assert-ProcessState $app.Id
    if($app.Id -eq $legacy.Id -or $trayHost -eq $legacyHost -or
       [TrayProbe]::Host($app.Id) -ne $trayHost -or [TrayProbe]::Registered($app.Id,$trayHost).Width -le 0){
        throw 'distinct icons required'
    }
    Write-Step 'two-instances' @{independent=$true;icons=2}
}

function Confirm-OldData {
    if((Get-PairedFile $oldConfig) -cne $oldData){throw 'old sample changed'}
}

function Confirm-PairRetention {
    $script:stage='retained-history'
    Assert-ProcessState
    $receipt=python -I -B (Join-Path $PSScriptRoot 'retained.py') $RunId
    if($LASTEXITCODE -or $receipt -cne 'verified'){throw 'history or settings'}
    Write-Step 'retained-history' @{integrity=$true;success=$true;preferences=$true}
}

function Invoke-RealUpgrade {
    $script:stage='launch-earlier'
    Assert-Installed $earlier $true
    $script:app=New-AppProcess
    $launch=[Desktop]::PrepareLaunch()
    try{
        Start-VerifiedProcess $app
        [void][Desktop]::AllowSetForegroundWindow($app.Id)
    }finally{[Desktop]::Release($launch)}
    $script:settings=Wait-Window $settingsTitle
    $script:trayHost=[TrayProbe]::Host($app.Id)
    Assert-ProcessState $app.Id
    Set-PairAppearance
    Test-DuplicateLaunch
    Confirm-BothActive
    $saved=Get-PairedFile $configuration
    foreach($name in 'busy-upgrade','busy-uninstall'){
        $script:stage=$name
        Assert-Installed $earlier $true
        Assert-ProcessState $app.Id
        if($name -ceq 'busy-upgrade'){Invoke-Package $current -DesktopShortcut -Expected 10}
        else{Invoke-Removal -Running}
        Assert-Installed $earlier $true
        Assert-ProcessState $app.Id
        Assert-StartupValue $true
        if($saved -cne (Get-PairedFile $configuration)){throw 'busy state changed'}
        Confirm-OldData
        Save-PairedCheckpoint $name -Next -StatusCode
    }
    $script:stage='before-upgrade'
    Stop-InstalledApp
    $priorData=Get-NextFiles
    $script:stage='upgrade'
    Invoke-Package $current -DesktopShortcut
    $script:installed=Get-InstallProof $current $true
    Assert-StartupValue $true
    if($priorData -cne (Get-NextFiles)){throw 'lost upgrade data'}
    Confirm-OldData
    Save-PairedCheckpoint upgraded -Next -StatusCode
    $script:stage='reject-downgrade'
    Invoke-Package $earlier -DesktopShortcut -Expected 13
    Assert-Installed $current $true
    Assert-StartupValue $true
    if($priorData -cne (Get-NextFiles)){throw 'changed downgrade data'}
    Confirm-OldData
    Save-PairedCheckpoint downgrade -Next -StatusCode
    Write-Step 'upgrade-controls' @{preserved=$true;startup=$true;blocked=$true}
}

function Test-PairedDesktop {
    if($Scenario -eq 'B'){
        Start-PairNext
        Invoke-CurrentTray 'app.settings'
        Set-PairAppearance
        Set-PairAnnotation
        [Desktop]::Close($app.Id,$settings)
        Wait-Window $settingsTitle -Closed
        Start-PairLegacy
    }else{
        Start-PairLegacy
        if($Scenario -eq 'C'){Invoke-RealUpgrade}
        Start-PairNext -FirstStart:($Scenario -ceq 'A')
        Invoke-CurrentTray 'app.settings'
        if($Scenario -eq 'C'){
            Invoke-Control $settings 'nav-appearance'
            [void](Wait-Controls $settings @('theme-dark','accent-teal') @('theme-dark','accent-teal'))
            Assert-StartupValue $true
        }else{
            Set-PairAppearance
        }
        if ($Scenario -ceq 'A') {Test-InstalledAbout}
        Set-PairAnnotation -Conflict
        [Desktop]::Close($app.Id,$settings)
        Wait-Window $settingsTitle -Closed
    }
    Confirm-BothActive
    Confirm-OldData
    if($Scenario -ceq 'H'){Test-GuestExplorer}
    Test-PairDuplicate next
    Test-PairDuplicate legacy
    Test-PairKeyCollision
    Test-PairPanel
    $script:stage='before-old-actions'
    $snap=Get-NextFiles
    Test-LegacyWindows -FitGuestSettings
    Test-LegacyKey
    if($snap -cne (Get-NextFiles)){throw 'old commands changed Next'}
    Confirm-BothActive
    Confirm-OldData
    Write-Step 'paired-interactions' @{two_trays=$true;two_shortcuts=$true;isolated=$true}
}

function Invoke-PairedCase {
    Save-PairedCheckpoint empty
    if($Scenario -ceq 'B'){
        Install-NextPackage
        Save-PairedCheckpoint current -Next
        Install-LegacyPackage
        Assert-Installed $current $true
        Save-PairedCheckpoint both -Next
    }else{
        Install-LegacyPackage
        Save-PairedCheckpoint legacy
        if($Scenario -eq 'C'){
            Install-NextPackage -PreviousVersion
            Save-PairedCheckpoint older -Next
        }else{
            Install-NextPackage
            Save-PairedCheckpoint both -Next
        }
    }
    Test-PairedDesktop
    if($Scenario -cin 'A','H'){
        $snap=Get-NextFiles
        Stop-PairLegacy
        Confirm-OldData
        Uninstall-LegacyPackage
        Assert-ProcessState $app.Id
        Assert-Installed $current $true
        Assert-StartupValue $true
        if($snap -cne (Get-NextFiles)){throw 'legacy uninstall affected Next'}
        Save-PairedCheckpoint next-survives -Next
        Test-PairPanel
        Test-PairDuplicate next
        Stop-PairNext
        Start-PairNext -ReturnStart:($Scenario -ceq 'A')
        Test-PairPanel
        if($noteProbe){Test-GuestNotepad}
        Stop-PairNext
        Uninstall-NextPackage
    }else{
        Stop-PairNext
        Assert-LegacyFiles
        Confirm-OldData
        $script:oldState=Get-OldState
        Uninstall-NextPackage
        Assert-OldRunning
        Assert-LegacyFiles
        Confirm-OldData
        Save-PairedCheckpoint legacy-survives
        $snap=Get-NextFiles
        Test-LegacyKey
        Test-PairDuplicate legacy
        Test-LegacyWindows -FitGuestSettings
        Stop-PairLegacy
        Start-PairLegacy
        Test-LegacyKey
        Stop-PairLegacy
        Uninstall-LegacyPackage
        if($snap -cne (Get-NextFiles)){throw 'old removal affected retained Next data'}
    }
    Confirm-OldData
    Confirm-PairRetention
    Assert-FreePairKeys
    Save-PairedCheckpoint retained
}

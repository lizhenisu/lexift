# Bounded to an independently restored and attested single-user guest.
using namespace Lexift.Appearance
using namespace Lexift.Installation

function Assert-RemovalAuthorization {
    if($Scenario -cnotin 'F','D' -or @($binding.scenarios).Count -ne 1 -or $binding.scenarios[0] -cne $Scenario -or
        $trusted.next.archived_m7 -or $trusted.next.role -cne 'current' -or $current.digest -ine $trusted.next.setup_sha256){
        throw 'wrong interactive installer'
    }
    if($Scenario -ceq 'D'){
        if(!$ClearVerifiedSamples -or $KeepProof -cnotmatch '^[a-f0-9]{64}$' -or $KeepInstaller -cne $trusted.next.setup_sha256){
            throw 'missing independent retention proof'
        }
    }elseif($ClearVerifiedSamples -or $KeepInstaller -or $KeepProof){throw 'purge flag on keep test'}
}

function Get-RemovalSamples {
    $names=@($presetSamples.Keys)+@('config.toml','recent.sqlite3')
    Assert-ExactEntries $profileRoot $sampleOwner $names
    $all=@()
    foreach($name in $names){
        $path=Join-Path $profileRoot $name
        if((Get-Item -LiteralPath $path -Force).IsReadOnly){throw 'read only sample'}
        $actual=Get-PairedFile $path
        $all+=$actual
        if($name -cin $presetSamples.Keys -and $actual -cne $presetSamples[$name]){
            throw 'unexpected preset contents'
        }
    }
    Assert-ExactEntries $profileRoot $sampleOwner $names
    return $all -join '|'
}

function Assert-RemovalTarget {
    Assert-RemovalAuthorization
    Assert-NoLegacy
    Assert-ProcessState
    Assert-Installed $current $true
    Assert-StartupValue $true
    if((Get-RemovalSamples) -cne $sampleDigest){throw 'removal samples changed'}
}

function Start-RemovalDialog {
    Assert-RemovalTarget
    $image=$installed['Uninstall.exe']
    $process=[Diagnostics.Process]::new()
    $child=$null
    try{
        $process.StartInfo.FileName=$uninstaller
        $process.StartInfo.UseShellExecute=$false
        $process.StartInfo.WorkingDirectory=$evidence
        # No options. NSIS must create its interactive self-copy.
        $stream=[IO.File]::Open($uninstaller,'Open','Read','Read')
        try{
            if([Native]::FileIdentity($stream.SafeFileHandle) -cne $image.id -or
                [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)) -cne $image.digest){
                throw 'unknown uninstaller'
            }
            if(!$process.Start()){throw 'removal launch'}
            [void][Desktop]::AllowSetForegroundWindow($process.Id)
        }finally{$stream.Dispose()}
        if(!$process.WaitForExit(12000) -or $process.ExitCode -ne 0){throw 'removal launcher'}
        $script:stage='verify-self-copy'
        $items=@(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($process.Id)")
        if($items.Count -ne 1 -or $items[0].SessionId -ne $sessionId){throw 'expected one interactive child'}
        $instance=$items[0]
        $child=[Diagnostics.Process]::GetProcessById($instance.ProcessId)
        # Preserve the process object through exit. Reopening a PID after
        # the NSIS child has ended cannot reliably return its exit status.
        if($child.SafeHandle.IsInvalid -or $child.HasExited){throw 'lost removal child'}
        $temp=Join-Path $local 'Temp'
        $path=[Wizard]::ExistingLongName($child.MainModule.FileName)
        $other=[Wizard]::ExistingLongName($instance.ExecutablePath)
        $actualTemp=[Wizard]::ExistingLongName([IO.Path]::GetTempPath().TrimEnd('\'))
        if($child.StartTime -lt $process.StartTime -or $child.SessionId -ne $sessionId -or $path -ine $other){
            throw 'unexpected self copy process'
        }
        if($actualTemp -ine $temp -or ![Native]::Inspect($temp,$true) -or
            !$path.StartsWith($temp+'\',[StringComparison]::OrdinalIgnoreCase)){
            throw 'unexpected temporary location'
        }
        if([Native]::Hash($path) -cne $image.digest){throw 'wrong self copy hash'}
        $argsParts=$instance.CommandLine -split '_\?='
        if($argsParts.Count -ne 2 -or $argsParts[0] -match '/S\b|DELETEUSERDATA' -or
            $argsParts[1] -inotin $installRoot,($installRoot+'\') -or
            [Native]::Inspect($argsParts[1].TrimEnd('\'),$true) -cne $installed.root){
            throw 'unexpected uninstaller command'
        }
        Write-Step 'verified-uninstaller' @{launcher=$true;interactive=$true;child=$true;digest=$true}
        $script:dialogProcess=$child
        $child=$null
    }finally{
        if($child){$child.Dispose()}
        $process.Dispose()
    }
}

function Confirm-RemovalFocus {
    $id=$dialogProcess.Id
    if($dialogProcess.HasExited -or ![Wizard]::Visible($id,$removalWindow)){throw 'dialog closed'}
    if([Desktop]::GetForegroundWindow() -ne $removalWindow){
        # Reactivate only the previously checked uninstaller via its title
        # bar. The click API verifies the PID and the exact HWND at the hit.
        $client=[Desktop]::Client($id,$removalWindow)
        $middle=[int]($client.Left+$client.Width/2)
        [Desktop]::Click($id,$removalWindow,$middle,($client.Top-11))
        $timer=[Diagnostics.Stopwatch]::StartNew()
        while([Desktop]::GetForegroundWindow() -ne $removalWindow){
            if($timer.ElapsedMilliseconds -gt 1500){throw 'dialog focus'}
            [Threading.Thread]::Sleep(50)
        }
    }
    if([Wizard]::UninstallWindow($id) -ne $removalWindow){throw 'unknown dialog'}
}

function Wait-RemovalPage([int]$Expected){
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do{
        if($dialogProcess.HasExited){throw 'uninstaller stopped before confirmation'}
        $owner=$dialogProcess.Id
        $window=[Wizard]::UninstallWindow($owner)
        if($window -ne [IntPtr]::Zero){
            $option=[IntPtr]::Zero
            $mode=[Wizard]::RemovalOption($owner,$window,$installRoot,[ref]$option)
            if($mode -eq 1 -and $Expected -eq 0){throw 'purge enabled by default'}
            if($mode -eq $Expected){
                if($Expected -eq 0){
                    $script:removalOption=$option
                    $script:removalWindow=$window
                }elseif($window -ne $removalWindow -or $option -ne $removalOption){throw 'wizard replaced'}
                return
            }
        }
        [Threading.Thread]::Sleep(80)
    }while($timer.ElapsedMilliseconds -lt 9400)
    throw 'unknown removal page'
}

function Wait-RemovalHelper {
    # The NSIS parent displays a generic dialog for several different
    # failures. Capture the actual deployment helper status while its
    # process handle is still available, without inspecting other apps.
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do{
        $helpers=@([Diagnostics.Process]::GetProcessesByName('deploy'))
        try{
            if($helpers.Count -gt 1){throw 'unexpected deployment helper'}
            if($helpers.Count -eq 1){
                $helper=$helpers[0]
                try{
                    if($helper.SafeHandle.IsInvalid -or $helper.HasExited){break}
                    $path=[Wizard]::ExistingLongName($helper.MainModule.FileName)
                    if($helper.SessionId -ne $sessionId -or $helper.StartTime -lt $dialogProcess.StartTime -or
                        !$path.StartsWith(((Join-Path $local 'Temp')+'\'),[StringComparison]::OrdinalIgnoreCase) -or
                        [IO.Path]::GetFileName($path) -ine 'deploy.exe' -or
                        [Native]::Hash($path) -ine $trusted.next.deploy_sha256){throw 'unknown deployment helper'}
                }catch [InvalidOperationException]{
                    if($helper.HasExited){break}
                    throw
                }
                if(!$helper.WaitForExit(20000) -or $null -eq $helper.ExitCode){throw 'lost helper'}
                Write-Step 'deployment-result' @{observed=$true;exit=$helper.ExitCode}
                return
            }
        }finally{foreach($item in $helpers){$item.Dispose()}}
        [Threading.Thread]::Sleep(12)
    }while($timer.ElapsedMilliseconds -lt 2500 -and !$dialogProcess.HasExited)
    Write-Step 'deployment-result' @{observed=$false}
}

function Invoke-RemovalWizard {
    $script:stage='uninstall-approval'
    Assert-RemovalAuthorization
    Save-PairedCheckpoint empty
    Install-NextPackage
    $script:sampleOwner=[Native]::Inspect($profileRoot,$true)
    $script:presetSamples=[ordered]@{}
    foreach($name in 'capture-parameters.toml','capture-regions.toml','capture.toml','clipboard.toml',
            'custom-capture.toml','save-paths.toml'){
        $path=Join-Path $profileRoot $name
        if([Native]::Hash($path) -cne [Native]::Hash((Join-Path $PSScriptRoot "samples/$name"))){
            throw 'preset sample binding'
        }
        $presetSamples[$name]=Get-PairedFile $path
    }
    Assert-ExactEntries $profileRoot $sampleOwner @($presetSamples.Keys)
    Save-PairedCheckpoint current -Next
    Start-PairNext
    Invoke-CurrentTray 'app.settings'
    Set-PairAppearance
    Set-PairAnnotation
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Stop-PairNext
    Confirm-PairRetention
    $script:stage='sample-manifest'
    $script:sampleDigest=Get-RemovalSamples
    $script:dialogProcess=$null
    $script:stage='open-uninstaller'
    try{
        Set-TestFocus
        Start-RemovalDialog
        $script:stage='default-page'
        Wait-RemovalPage 0
        Write-Step 'removal-default' @{clear=$false;samples=8;presets=6;owned=$true}
        # Leave a settled frame for the independent console viewer.
        [Threading.Thread]::Sleep(9100)
        $owner=$dialogProcess.Id
        $purge=$Scenario -ceq 'D'
        if($purge){
            $script:stage='opt-in'
            Assert-RemovalTarget
            Confirm-RemovalFocus
            [Wizard]::SelectRemoval($owner,$removalWindow,$installRoot,$removalOption)
            Wait-RemovalPage 1
            Write-Step 'explicit-removal' @{checked=$true;baseline=$KeepProof;verified=$true}
            [Threading.Thread]::Sleep(9100)
        }
        $script:stage='confirm-removal'
        Assert-RemovalTarget
        Confirm-RemovalFocus
        $reader=$null
        try{
            if($BriefReader){
                $target=$installed['LICENSE.txt']
                $reader=[BriefReader]::new($installRoot,$target.id,$target.digest,$RunId)
            }
            [Wizard]::ConfirmRemoval($owner,$removalWindow,$installRoot,$removalOption,$purge)
            $script:stage='finish-removal'
            Wait-RemovalHelper
            if($reader){
                $observedMs=$reader.Completed()
                Write-Step 'brief-reader' @{delay=$observedMs;released=$true}
            }
        }finally{if($reader){$reader.Dispose()}}
        $timer=[Diagnostics.Stopwatch]::StartNew()
        [Threading.Thread]::Sleep(480)
        do{
            if($dialogProcess.HasExited){throw 'no finish confirmation'}
            if([Wizard]::DismissRemovalFailure($owner,$removalWindow)){
                $script:stage='removal-error'
                $timer.Restart()
                while(!$dialogProcess.HasExited -and $timer.ElapsedMilliseconds -lt 4000){
                    [Threading.Thread]::Sleep(90)
                    if([Wizard]::CloseAbortedRemoval($owner,$removalWindow)){break}
                }
                if($dialogProcess.WaitForExit(5000) -and $null -ne $dialogProcess.ExitCode){
                    $script:exitStatus=$dialogProcess.ExitCode
                    Write-Step 'uninstaller-error' @{exit=$exitStatus}
                }
                throw 'interactive uninstall failed'
            }
            if([Wizard]::FinishReady($owner,$removalWindow)){
                [Threading.Thread]::Sleep(150)
                if([Wizard]::FinishReady($owner,$removalWindow)){break}
            }
            if($timer.ElapsedMilliseconds -gt 26000){throw 'missing finish page'}
            [Threading.Thread]::Sleep(95)
        }while($true)
        $gap=$null
        try{
            $gap=[Wizard]::SidebarGap($owner,$removalWindow)
            Write-Step 'uninstall-layout' @{pixels=$gap;clear=($gap -ge 12)}
            [Threading.Thread]::Sleep(9100)
        }finally{
            Confirm-RemovalFocus
            [Wizard]::FinishRemoval($owner,$removalWindow)
        }
        if(!$dialogProcess.WaitForExit(12000)){throw 'uninstaller did not exit'}
        if($null -eq $dialogProcess.ExitCode){throw 'unavailable uninstaller result'}
        if($dialogProcess.ExitCode -ne 0){throw 'nonzero uninstaller exit'}
        Write-Step 'removal-finished' @{closed=$true;exit=$dialogProcess.ExitCode;clear=$purge}
    }catch{
        # If a checked self-copy is still on its initial page, request
        # cancellation. Do not touch an unknown window or confirm removal.
        if($dialogProcess -and !$dialogProcess.HasExited -and $stage -cin 'default-page','opt-in','confirm-removal'){
            try{
                $id=$dialogProcess.Id
                $active=[Wizard]::Active($id)
                if($active -and [Wizard]::Cancel($id,$active)){
                    $cancelTime=[Diagnostics.Stopwatch]::StartNew()
                    while(!$dialogProcess.HasExited -and $cancelTime.ElapsedMilliseconds -lt 3000){
                        if([Wizard]::ConfirmCancel($id,$active)){break}
                        [Threading.Thread]::Sleep(100)
                    }
                }
            }catch [System.Management.Automation.MethodInvocationException] {}
        }
        throw
    }finally{if($dialogProcess){$dialogProcess.Dispose()}}
    $script:stage='verify-interactive-removal'
    Assert-NoLegacy
    Assert-OldState
    Assert-ProcessState
    Assert-FreePairKeys
    Assert-StartupValue $false
    if([Native]::Inspect($installRoot,$true) -or [Native]::Inspect($programLink,$false) -or
        [Native]::Inspect($desktopLink,$false)){throw 'installed files remain'}
    foreach($view in 'Registry64','Registry32'){
        foreach($hive in 'CurrentUser','LocalMachine'){
            if($null -ne (Get-Registration LexiftNext $hive $view)){throw 'registration remains'}
        }
        if($null -ne (Get-StartupValue LexiftNext $view)){throw 'startup entry remains'}
    }
    if($purge){
        Assert-EmptyState
        Save-PairedCheckpoint cleared
    }else{
        if((Get-RemovalSamples) -cne $sampleDigest){throw 'default removal damaged samples'}
        Confirm-PairRetention
        Save-PairedCheckpoint retained
    }
    if($BriefReader -and $observedMs -lt 85){throw 'sharing test not observed'}
    if($gap -lt 12){throw 'insufficient illustration gap'}
    Write-Step 'removal-verified' @{clear=$purge;presets=6;samples=8;uninstalled=$true}
}

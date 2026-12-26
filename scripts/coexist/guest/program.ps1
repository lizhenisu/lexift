# Only K or Q runs the verified production executable in a clean guest.
using namespace Lexift.Appearance
using namespace Lexift.Coexist
using namespace System.Security.Cryptography

function Invoke-GuestProgram {
    $script:stage='guest-isolation'
    if ($Scenario -cnotin 'K','Q' -or ($inventory.scenarios -join '') -cne $Scenario -or
        $run -cnotmatch '^[a-f0-9]{10}$' -or $PSHOME -ine "$runtime\sh" -or
        $PSScriptRoot -ine "$qadir\scripts\coexist\guest" -or $env:USERNAME -cne "LxGuest-$run" -or
        $env:COMPUTERNAME -ine "LX$run" -or $qadir -ine "$local\QA-$run-$Scenario" -or
        $spec.next.archived_m7 -or !$spec.next.manifest_digest_checked -or
        (Get-CimInstance Win32_ComputerSystem).Model -ine 'Virtual Machine' -or
        @(Get-CimInstance Win32_NetworkAdapter|Where-Object {$_.PhysicalAdapter -or $_.NetEnabled}).Count -or
        @(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=4').Count) {throw 'guest binding'}
    foreach($name in 'vmicrdv','vmicguestinterface'){
        $svc=Get-Service -Name $name
        if ($svc.Status -ne 'Stopped' -or $svc.StartType -ne 'Disabled') {throw 'redirection'}
    }
    Assert-BlankProducts
    $file='target/next/lexift-next.exe'
    $binary=$spec.next.binary_sha256.ToUpperInvariant()
    $exe=Join-Path $qadir $file
    $needed=@('scripts/appearance/Desktop.cs','scripts/appearance/automation.ps1',
        'scripts/installation/Native.cs','scripts/background/Entry.cs','scripts/background/fixture.ps1',
        'scripts/coexist/guest/program.ps1',$file)
    if ($Scenario -ceq 'K') {
        $needed+=@('scripts/history/controls.ps1','scripts/coexist/guest/GuestHistory.cs',
            'scripts/coexist/guest/GuestSamples.cs','scripts/coexist/guest/history.ps1')
    } else {
        $needed+=@('scripts/coexist/guest/GuestScene.cs','scripts/coexist/guest/SceneImage.cs',
            'scripts/coexist/guest/SceneClipboard.cs','scripts/coexist/guest/scene.ps1')
    }
    foreach ($item in $needed) {
        $row=@($inventory.files | Where-Object name -ceq $item)
        if ($row.Count -ne 1) {throw 'missing input'}
        Assert-File (Join-Path $qadir $item) $row[0].sha256
    }
    Assert-File $exe $binary
    $script:stage='guest-load'
    Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase,System.Drawing.Common,System.Security.Cryptography.ProtectedData
    $parts=@($needed|Where-Object {$_ -like '*.cs'}|ForEach-Object {Join-Path $qadir $_})
    Add-Type -Path $parts
    . (Join-Path $qadir 'scripts/appearance/automation.ps1')
    . (Join-Path $qadir 'scripts/background/fixture.ps1')
    $uiaCache=New-Cache
    $evidence=Join-Path $qadir "target/case-$Scenario"
    [void](New-Item -ItemType Directory -Path $evidence -ErrorAction Stop)
    $script:stage='guest-source'
    $script:app=$null
    $script:source=$null
    $before=[Desktop]::UsePhysicalCoordinates()
    $image=[IO.File]::Open($exe,'Open','Read','Read')
    try {
        if ([Convert]::ToHexString([SHA256]::HashData($image)) -cne $binary) {throw 'changed image'}
        if ($Scenario -ceq 'K') {
            . (Join-Path $qadir 'scripts/coexist/guest/history.ps1')
            $script:source=[GuestHistory]::new($run)
            Test-GuestHistory
        } else {
            . (Join-Path $qadir 'scripts/coexist/guest/scene.ps1')
            $script:source=[GuestScene]::new($run)
            Test-GuestScene
        }
    } finally {
        if ($null -ne $source) {$source.Dispose()}
        if ($null -ne $app) {$app.Dispose()}
        $image.Dispose()
        [Desktop]::RestoreCoordinates($before)
    }
    Assert-File $exe $binary
    $receipt=@{case=$Scenario;source=$spec.next.setup_sha256;binary=$binary;portable=$true}
    if ($Scenario -ceq 'K') {
        $receipt+=@{launches=2;exclusions=3;protected=$true}
    } else {
        $receipt+=@{launches=1;formats=2;pixels=86016}
    }
    Write-LabSignal 'passed' $receipt
}

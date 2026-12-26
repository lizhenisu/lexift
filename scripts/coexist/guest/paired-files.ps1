# Fixed paths and hashes only. Never run a registry command string.
using namespace Lexift.Installation

function Assert-LegacyStopped {
    if (@(Get-Process -Name lexift -ErrorAction SilentlyContinue).Count){throw 'legacy process present'}
    $mutex=$null
    if ([Threading.Mutex]::TryOpenExisting('Local\Lexift.SingleInstance.0.1',[ref]$mutex)){
        $mutex.Dispose()
        throw 'legacy instance present'
    }
}

function Assert-NoLegacy {
    Assert-LegacyStopped
    foreach ($file in $oldExe,$oldUninstaller,$oldDesktop,"$programs\Lexift.lnk","$programs\Lexift\Lexift.lnk"){
        if([Native]::Inspect($file,$false)){throw 'legacy file remains'}
    }
    foreach ($view in 'Registry64','Registry32'){
        if($null -ne (Get-Registration Lexift CurrentUser $view) -or
           $null -ne (Get-Registration Lexift LocalMachine $view) -or
           $null -ne (Get-StartupValue Lexift $view)){throw 'legacy registration remains'}
    }
    if(Test-Path -LiteralPath 'HKCU:\Software\Lexift\Lexift'){throw 'legacy product key remains'}
}

function Get-LegacyShortcut([string]$Path) {
    $id=[Native]::Inspect($Path,$false)
    if(!$id){throw 'legacy shortcut missing'}
    $hostShell=New-Object -ComObject WScript.Shell
    $explorerShell=New-Object -ComObject Shell.Application
    $shortcut=$folder=$entry=$null
    try {
        $shortcut=$hostShell.CreateShortcut($Path)
        $folder=$explorerShell.NameSpace([IO.Path]::GetDirectoryName($Path))
        $entry=$folder.ParseName('Lexift.lnk')
        if($shortcut.TargetPath -ine $oldExe -or $shortcut.Arguments -cne '' -or
            $entry.ExtendedProperty('System.AppUserModel.ID') -cne 'com.lexift.app' -or
            [Native]::Inspect($Path,$false) -cne $id){throw 'legacy shortcut target or id'}
        return "$id-$([Native]::Hash($Path))"
    }finally{
        foreach($obj in $entry,$folder,$shortcut,$explorerShell,$hostShell){
            if($obj){[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($obj)}
        }
    }
}

function Get-LegacyProof {
    $record=Get-Registration Lexift
    if(!$record -or $record.DisplayName -cne 'Lexift' -or $record.Publisher -cne 'Lexift' -or
        $record.DisplayVersion -cne $trusted.legacy.setup.version -or $record.InstallLocation -ine $oldDirectory -or
        $record.UninstallString -ine ('"'+$oldUninstaller+'"')){throw 'legacy uninstall entry'}
    $product=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Lexift\Lexift')
    if(!$product){throw 'legacy product entry missing'}
    try{
        if($product.GetValue('') -ine $oldDirectory){throw 'legacy directory'}
    }finally{$product.Dispose()}
    $exe=[Native]::Inspect($oldExe,$false)
    $remove=[Native]::Inspect($oldUninstaller,$false)
    $versionInfo=[Diagnostics.FileVersionInfo]::GetVersionInfo($oldExe)
    if(!$exe -or !$remove -or $versionInfo.ProductVersion -cne $trusted.legacy.app.version -or
        [Native]::Hash($oldExe) -ine $trusted.legacy.binary_sha256){throw 'legacy program identity'}
    $links=@(@("$programs\Lexift.lnk","$programs\Lexift\Lexift.lnk")|Where-Object {[Native]::Inspect($_,$false)})
    if($links.Count -ne 1){throw 'legacy menu link'}
    return [ordered]@{root=[Native]::Inspect($oldDirectory,$true);exe=$exe;remove=$remove
        uninstall=[Native]::Hash($oldUninstaller);menu=(Get-LegacyShortcut $links[0]);desktop=(Get-LegacyShortcut $oldDesktop)}
}

function Assert-LegacyFiles {
    $actual=Get-LegacyProof
    foreach($field in $actual.Keys){
        if($oldFiles[$field] -cne $actual[$field]){throw 'legacy payload or shortcut changed'}
    }
    if($null -ne (Get-StartupValue Lexift)){throw 'unexpected legacy startup'}
}

function Install-LegacyPackage {
    $script:stage='install-legacy'
    Assert-NoLegacy
    Invoke-Silent $setupPath $legacySetupId $legacyDigest '/S'
    Assert-LegacyStopped
    $script:stage='legacy-files'
    $script:oldFiles=Get-LegacyProof
    Write-Step 'legacy-files' @{app=$trusted.legacy.app.version;shell=(Get-Registration Lexift).DisplayVersion
        app_id=$true;desktop=$true;menu=$true;payload=$true;uninstaller=$oldFiles.uninstall}
    # rc.18 uses schema 18. Keep the old user on a distinct light theme.
    # No service credentials, selection watcher, clipboard collection or login.
    if (Test-Path -LiteralPath "$roaming\Lexift"){throw 'legacy profile already exists'}
    [void](New-Item -ItemType Directory -Path "$roaming\Lexift")
    $sample=@('schema_version = 18','[settings]','target_language = "fr"','ui_language = "en-US"',
        'theme = "light"','launch_at_login = false','selection_toolbar = false',
        'clipboard_history_enabled = false','ocr_enabled = false','') -join [char]10
    $stream=[IO.File]::Open($oldConfig,'CreateNew','Write','None')
    try{$stream.Write([Text.Encoding]::UTF8.GetBytes($sample));$stream.Flush($true)}finally{$stream.Dispose()}
    $script:oldData=Get-PairedFile $oldConfig
    $script:oldState=Get-OldState
}

function Uninstall-LegacyPackage {
    $script:stage='remove-legacy'
    Assert-LegacyStopped
    Assert-LegacyFiles
    $before=Get-PairedFile $oldConfig
    # The uninstaller was absent before installation. Match the file generated
    # by the verified installer again under the same open handle at launch.
    Invoke-Silent $oldUninstaller $oldFiles.remove $oldFiles.uninstall '/S'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do{
        [Threading.Thread]::Sleep(120)
        $remains=$null -ne (Get-Registration Lexift) -or [Native]::Inspect($oldExe,$false) -or
            [Native]::Inspect($oldUninstaller,$false) -or [Native]::Inspect($oldDesktop,$false) -or
            [Native]::Inspect("$programs\Lexift.lnk",$false) -or [Native]::Inspect("$programs\Lexift\Lexift.lnk",$false)
        if($timer.ElapsedMilliseconds -gt 30000){throw 'legacy removal timeout'}
    }while($remains)
    Assert-NoLegacy
    if((Get-PairedFile $oldConfig) -cne $before){throw 'legacy configuration not retained'}
    $script:oldState=Get-OldState
    Write-Step 'legacy-retained' @{data=$true;absent=$true}
}

function Get-PairedFile([string]$Path){
    $id=[Native]::Inspect($Path,$false)
    if(!$id -or [IO.FileInfo]::new($Path).Length -gt 4MB){throw 'unexpected test file'}
    $digest=[Native]::Hash($Path)
    if([Native]::Inspect($Path,$false) -cne $id){throw 'test file changed'}
    return "$id-$digest"
}

function Get-NextFiles {
    if(Test-Path -LiteralPath "$nextHistory-journal"){throw 'history transaction active'}
    $pair=(Get-PairedFile $configuration)+'|'+(Get-PairedFile $nextHistory)
    [Threading.Thread]::Sleep(120)
    if($pair -cne ((Get-PairedFile $configuration)+'|'+(Get-PairedFile $nextHistory))){
        throw 'next data changed while sampling'
    }
    return $pair
}

# File.Copy inherits the read-only optical medium's attributes. Create a
# normal user file, exactly as the app does. Never change an existing file.
function New-GuestPreset([string]$Template,[string]$Destination) {
    if(![Native]::Inspect($Template,$false)){throw 'missing preset'}
    $item=Get-Item -LiteralPath $Template -Force
    if($item.Length -le 0 -or $item.Length -gt 2048){throw 'unexpected template size'}
    $bytes=[IO.File]::ReadAllBytes($Template)
    $stream=[IO.File]::Open($Destination,'CreateNew','ReadWrite','None')
    try{
        $id=[Native]::FileIdentity($stream.SafeFileHandle)
        $stream.Write($bytes)
        $stream.Flush($true)
    }finally{$stream.Dispose()}
    if([Native]::Inspect($Destination,$false) -cne $id -or (Get-Item -LiteralPath $Destination -Force).IsReadOnly -or
        [Native]::Hash($Template) -cne [Native]::Hash($Destination)){throw 'preset copy mismatch'}
}

function Install-NextPackage([switch]$PreviousVersion){
    $script:stage='install-next'
    Assert-EmptyState
    $package=if($PreviousVersion){$earlier}else{$current}
    Invoke-Package $package -DesktopShortcut
    $script:installed=Get-InstallProof $package $true
    Assert-StartupValue $false
    Assert-ProcessState
    if([Native]::Inspect($profileRoot,$true)){throw 'unexpected Next profile'}
    $script:stage='sample-settings'
    [void](New-Item -ItemType Directory -Path $profileRoot)
    foreach($file in 'capture-parameters.toml','capture-regions.toml','capture.toml','clipboard.toml',
            'custom-capture.toml','save-paths.toml'){
        $src=Join-Path $PSScriptRoot "samples/$file"
        $dest=Join-Path $profileRoot $file
        New-GuestPreset $src $dest
    }
}

function Uninstall-NextPackage {
    $script:stage='remove-next'
    Assert-ProcessState
    Assert-Installed $current $true
    $data=Get-NextFiles
    Invoke-Removal
    Assert-StartupValue $false
    if($data -cne (Get-NextFiles)){throw 'next data not retained'}
    Write-Step 'next-retained' @{data=$true;absent=$true}
}

function Save-PairedCheckpoint {
    param([string]$Name,[switch]$Next,[switch]$StatusCode)
    $script:stage="file-$Name"
    $argsList=@('--case',$Scenario,'--run',$RunId,'--proof',$proof,'--proof-sha256',$ProofHash,
        '--guest-local',$local,'--stage',$Name)
    if($Name -cne 'empty'){$argsList+=@('--prior',$ledger)}
    if($Next){$argsList+=@('--registered-uninstaller',(Get-Registration).UninstallerSHA256)}
    if($StatusCode){$argsList+=@('--reported-exit',[string]$exitStatus)}
    $row=python -I -B (Join-Path $PSScriptRoot 'checkpoint.py') @argsList
    if($LASTEXITCODE){throw 'file checkpoint'}
    $status=$row | ConvertFrom-Json
    if(!$status.files_checked -or $status.stage -cne $Name){throw 'checkpoint stage'}
    $mode=if($Name -ceq 'empty'){'CreateNew'}else{'Append'}
    $stream=[IO.File]::Open($ledger,$mode,'Write','None')
    try{$stream.Write([Text.Encoding]::UTF8.GetBytes($row+[char]10));$stream.Flush($true)}finally{$stream.Dispose()}
}

function Confirm-PairedLedger{
    $verify=python -I -B (Join-Path $PSScriptRoot 'checkpoint.py') --case $Scenario --run $RunId --proof $proof --proof-sha256 $ProofHash --verify $ledger
    if($LASTEXITCODE -or !($verify | ConvertFrom-Json).file_matrix_passed){throw 'ledger verification'}
}

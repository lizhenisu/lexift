# Signed-in disposable guest only. All interactive checks run on its console.
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation
using namespace Lexift.Coexist
using namespace Lexift.TrayTest

function Test-GuestExplorer {
    $script:stage='shell-binding'
    if($Scenario -cne 'H' -or @($binding.scenarios).Count -ne 1 -or $binding.scenarios[0] -cne 'H' -or
        $env:COMPUTERNAME -ine "LX$RunId" -or $env:USERNAME -cne "LxGuest-$RunId" -or
        (Get-CimInstance Win32_ComputerSystem).Model -ine 'Virtual Machine' -or
        @(Get-CimInstance Win32_NetworkAdapter|Where-Object {$_.PhysicalAdapter -or $_.NetEnabled}).Count -or
        [TrayProbe]::Shell($true) -ne [IntPtr]::Zero){throw 'not an isolated shell test'}
    $before=[TrayProbe]::Shell($false)
    if($before -eq [IntPtr]::Zero){throw 'missing taskbar'}
    $processes=@(Get-Process -Name explorer |Where-Object SessionId -eq $sessionId)
    $image=Join-Path $env:SystemRoot 'explorer.exe'
    $restartable=$false
    try{
        # The Windows component store uses hard links for system binaries.
        # Check the actual OS image and its Microsoft signature. Product and
        # sample files still go through the strict single-link verifier.
        $windows=[Environment]::GetFolderPath('Windows','DoNotVerify')
        $file=Get-Item -LiteralPath $image -Force
        $signature=Get-AuthenticodeSignature -LiteralPath $image
        if($processes.Count -ne 1 -or $processes[0].Id -ne [TrayProbe]::ProcessId($before) -or
            $processes[0].MainModule.FileName -ine $image -or $env:SystemRoot -ine $windows -or
            $file.DirectoryName -ine $windows -or ($file.Attributes -band 1024) -or ($file.Directory.Attributes -band 1024) -or
            $signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notlike 'CN=Microsoft Windows*' -or
            $file.VersionInfo.OriginalFilename -inotin 'EXPLORER.EXE','EXPLORER.EXE.MUI'){
            throw 'unrecognized shell'
        }
        $oldId=$processes[0].Id
        $birth=$processes[0].StartTime
        $script:stage='shell-restart'
        $restartable=[GuestShell]::RestoreTaskbar($processes[0],$RunId)
        if(!$processes[0].HasExited){throw 'old shell still alive'}
    }finally{foreach($proc in $processes){$proc.Dispose()}}
    $script:stage='taskbar-created'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $steady=0
    $expected=0
    do{
        if($app.HasExited -or $legacy.HasExited){throw 'product quit during restart'}
        $now=[TrayProbe]::Shell($false)
        $owner=if($now -eq [IntPtr]::Zero){0}else{[TrayProbe]::ProcessId($now)}
        $ready=($owner -gt 0 -and $owner -ne $oldId -and
            [TrayProbe]::Registered($app.Id,$trayHost).Width -gt 0 -and
            [LegacyTray]::Bounds($legacy.Id,$legacyHost).Width -gt 0)
        if($ready -and $expected -eq $owner){++$steady}else{$steady=0}
        $expected=$owner
        if($steady -ge 6){break}
        if($timer.ElapsedMilliseconds -gt 25000){throw 'taskbar registration timeout'}
        [Threading.Thread]::Sleep(190)
    }while($true)
    $explorer=[Diagnostics.Process]::GetProcessById($owner)
    try{
        if($explorer.HasExited -or $explorer.MainModule.FileName -ine $image -or
            $explorer.SessionId -ne $sessionId -or $explorer.StartTime -le $birth){throw 'wrong shell replacement'}
    }finally{$explorer.Dispose()}
    Assert-OldRunning
    Assert-ProcessState $app.Id
    Assert-Installed $current $true
    Assert-LegacyFiles
    Assert-StartupValue $true
    if([Source]::Free(1,32) -or [Source]::Free(1,65) -or [Source]::Free(2,120)){throw 'lost hotkey'}
    Write-Step 'shell-replaced' @{fresh=$true;old_exited=$true;restartable=$restartable;icons=2;bindings=3}
}

function Write-Step([string]$Name,[hashtable]$Details){
    # Keep product-independent fields only in the host report.
    Write-Record 'events.jsonl' @{action=$Name;checks=$Details}
}

function Assert-FreePairKeys{
    foreach($key in 32,65){
        if(![Source]::Free(1,$key)){throw 'shortcut already occupied'}
    }
    if(![Source]::Free(2,120)){throw 'alternate occupied'}
}

function Assert-OldRunning{
    $procs=[Diagnostics.Process]::GetProcessesByName('lexift')
    try{
        if($legacy.HasExited -or $procs.Length -ne 1 -or $procs[0].Id -ne $legacy.Id -or
                $legacy.MainModule.FileName -ine $oldExe -or [LegacyTray]::Host($legacy.Id) -ne $legacyHost -or
                [LegacyTray]::Bounds($legacy.Id,$legacyHost).Width -le 0){throw 'unexpected legacy process'}
    }finally{foreach($process in $procs){$process.Dispose()}}
    $handle=$null
    if(![Threading.Mutex]::TryOpenExisting('Local\Lexift.SingleInstance.0.1',[ref]$handle)){throw 'legacy mutex'}
    $handle.Dispose()
}

function New-InstalledInstance([ValidateSet('next','legacy')][string]$Edition,[switch]$Plain) {
    $proc=[Diagnostics.Process]::new()
    $info=$proc.StartInfo
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    # Isolate the child streams so a failed interactive check can still
    # return its receipt while the apps remain intact for snapshot rollback.
    $info.RedirectStandardOutput=$true
    $info.RedirectStandardError=$true
    $info.WindowStyle='Hidden'
    $info.WorkingDirectory=$evidence
    if($Plain -and ($Edition -cne 'next' -or $Scenario -cne 'A')){throw 'unexpected launch'}
    if(!$Plain){$info.ArgumentList.Add('--background')}
    if($Edition -eq 'next'){
        $info.FileName=$installedExe
        if(!$Plain){$info.ArgumentList.Add('--en')}
        Start-VerifiedProcess $proc
    }else{
        Assert-LegacyFiles
        $info.FileName=$oldExe
        $guard=[IO.File]::Open($oldExe,'Open','Read','Read')
        try{
            if([Native]::FileIdentity($guard.SafeFileHandle) -cne $oldFiles.exe -or
                    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($guard)) -ine $trusted.legacy.binary_sha256){
                throw 'wrong installed legacy app'
            }
            if(!$proc.Start()){throw 'legacy launch failed'}
        }finally{$guard.Dispose()}
    }
    $null=$proc.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
    $null=$proc.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    return $proc
}

function Test-PairDuplicate([ValidateSet('next','legacy')][string]$Edition){
    $script:stage="duplicate-$Edition"
    Set-TestFocus
    $second=New-InstalledInstance $Edition
    try{
        if(!$second.WaitForExit(10000) -or $second.ExitCode -ne 0){throw 'second launch did not retire'}
    }finally{$second.Dispose()}
    Wait-TestFocus
    if($Edition -eq 'next'){Assert-ProcessState $app.Id}else{Assert-OldRunning}
    Write-Step $stage @{single=$true;foreground_returned=$true}
}

function Start-PairLegacy{
    $script:stage='old-start'
    Assert-LegacyStopped
    if(![Source]::Free(1,65)){throw 'old annotation key unavailable'}
    Set-TestFocus
    $script:legacy=New-InstalledInstance legacy
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do{
        if($legacy.HasExited){throw 'early legacy exit'}
        $script:legacyHost=[LegacyTray]::Host($legacy.Id)
        if($legacyHost -ne [IntPtr]::Zero -and [LegacyTray]::Bounds($legacy.Id,$legacyHost).Width -gt 0 -and
            ![Source]::Free(1,65)){break}
        if($timer.ElapsedMilliseconds -gt 19000){throw 'legacy tray or shortcut'}
        [Threading.Thread]::Sleep(60)
    }while($true)
    $script:legacyKey=$true
    Assert-OldRunning
    Wait-TestFocus
    Write-Step $stage @{tray=$true;annotation=$true;instance=$true}
}

# This path runs only in A. The verified legacy installation has synthetic
# preferences and is already running. The Next profile is still untouched.
function Assert-PassiveEntry {
    if($app.HasExited -or [Desktop]::GetForegroundWindow() -ne $source.Window -or
       [Desktop]::Find($app.Id,$settingsTitle) -ne [IntPtr]::Zero){
        throw 'interactive startup'
    }
}

function Confirm-NewUserTip {
    $script:stage='first-desktop'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-PassiveEntry
        $tip=[Desktop]::Find($app.Id,'Lexift Next')
        if ($tip -ne [IntPtr]::Zero){break}
        if($timer.ElapsedMilliseconds -gt 7000){throw 'first tip not shown'}
        [Threading.Thread]::Sleep(20)
    }while($true)
    $shown=$timer.ElapsedMilliseconds
    if(![TrayProbe]::IsPassiveHint($app.Id,$tip)){throw 'tip role'}
    $tree=Wait-Controls $tip @('tip-status')
    if($tree['tip-status'].name -cne 'Lexift Next is ready'){throw 'ready message'}
    $box=[Desktop]::Client($app.Id,$tip)
    $screen=@([Desktop]::Displays()|Where-Object {$_.Work.Contains($box)})
    if($screen.Count -ne 1 -or $screen[0].Dpi -ne [Desktop]::GetDpiForWindow($tip) -or
       [Math]::Abs($screen[0].Work.Right-$box.Right-$screen[0].Scale(16)) -gt 1 -or
       [Math]::Abs($screen[0].Work.Bottom-$box.Bottom-$screen[0].Scale(16)) -gt 1){throw 'tip position'}
    do {
        Assert-PassiveEntry
        if($timer.ElapsedMilliseconds-$shown -gt 7000){throw 'tip remained visible'}
        [Threading.Thread]::Sleep(25)
    }while([Desktop]::Owned($app.Id,$tip))
    $elapsed=$timer.ElapsedMilliseconds-$shown
    if($elapsed -lt 4300 -or $elapsed -gt 7000){throw 'tip lifetime'}
    $before=Get-PairedFile $configuration
    $receipt=python -I -B (Join-Path $PSScriptRoot 'retained.py') $RunId --initial
    if($LASTEXITCODE -or $receipt -cnotin 'absent','empty' -or (Get-PairedFile $configuration) -cne $before){
        throw 'default settings or history'
    }
    Assert-PassiveEntry
    Confirm-OldData
    Assert-OldRunning
    Write-Step 'first-desktop' @{foreground=$true;passive=$true;aligned=$true;duration_ms=$elapsed
        empty_history=$true;defaults=$true;old_unchanged=$true
        no_database=($receipt -ceq 'absent');empty_database=($receipt -ceq 'empty')}
}

function Confirm-ReturningUser {
    $script:stage='return-desktop'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $samples=0
    $duplicates=[Collections.Generic.List[Diagnostics.Process]]::new()
    try {
        do {
            Assert-PassiveEntry
            if ([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero){throw 'unexpected second tip'}
            ++$samples
            if($duplicates.Count -lt 3 -and $timer.ElapsedMilliseconds -ge 500){
                $normal=$duplicates.Count -ne 1
                $duplicates.Add((New-InstalledInstance next -Plain:$normal))
                continue
            }
            [Threading.Thread]::Sleep(40)
        }while($timer.ElapsedMilliseconds -lt 6000)
        if($samples -lt 60 -or $duplicates.Count -ne 3){throw 'short observation'}
        foreach ($copy in $duplicates) {
            if(!$copy.WaitForExit(1000) -or $copy.ExitCode -ne 0){throw 'duplicate'}
        }
    } finally {
        foreach($copy in $duplicates){$copy.Dispose()}
    }
    Assert-PassiveEntry
    Assert-ProcessState $app.Id
    if([Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero){throw 'late tip'}
    Write-Step 'return-desktop' @{foreground=$true;silent=$true;duplicates=3;normal=2;single=$true
        duration_ms=$timer.ElapsedMilliseconds;samples=$samples}
}

function Start-PairNext([switch]$FirstStart,[switch]$ReturnStart){
    if(($FirstStart -and $ReturnStart) -or (($FirstStart -or $ReturnStart) -and $Scenario -cne 'A')){
        throw 'unexpected first-run scenario'
    }
    if($FirstStart){
        Assert-OldRunning
        Confirm-OldData
        foreach($path in $configuration,$nextHistory){
            if(Test-Path -LiteralPath $path){throw 'new user already has Next data'}
        }
    }
    $script:stage='next-start'
    Assert-ProcessState
    if(![Source]::Free(1,32)){throw 'panel key unavailable'}
    Set-TestFocus
    $script:app=New-InstalledInstance next -Plain:$ReturnStart
    if($FirstStart){Confirm-NewUserTip}
    if($ReturnStart){Confirm-ReturningUser}
    $script:stage='next-start'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do{
        if($app.HasExited){throw 'early next exit'}
        $script:trayHost=[TrayProbe]::Host($app.Id)
        if($trayHost -ne [IntPtr]::Zero -and [TrayProbe]::Registered($app.Id,$trayHost).Width -gt 0 -and
            ![Source]::Free(1,32)){break}
        if($timer.ElapsedMilliseconds -gt 18000){throw 'next tray or shortcut'}
        [Threading.Thread]::Sleep(60)
    }while($true)
    Assert-ProcessState $app.Id
    Wait-TestFocus
    Write-Step $stage @{tray=$true;panel=$true;instance=$true}
}

function Stop-PairLegacy{
    Assert-OldRunning
    Invoke-LegacyMenu Quit
    $script:stage='old-quit'
    if(!$legacy.WaitForExit(12000) -or $legacy.ExitCode -ne 0){throw 'legacy exit'}
    $legacy.Dispose()
    $script:legacy=$null
    $script:legacyKey=$false
    Close-PairOverflow
    Wait-KeyState 65 $true
    Assert-LegacyStopped
    Write-Step $stage @{tray=$true;exit=$true}
}

function Invoke-CurrentTray([ValidateSet('app.settings','app.quit')][string]$Command,[switch]$Keyboard){
    $script:stage='next-icon'
    Assert-ProcessState $app.Id
    if([TrayProbe]::Shell($true) -ne [IntPtr]::Zero){throw 'overflow already open'}
    if($Keyboard){Invoke-Notification keyboard}else{Invoke-Notification right}
    $opened=[TrayProbe]::Shell($true)
    $script:stage='next-popup'
    $menu=Wait-Window 'Lexift Next · Menu'
    $tree=Wait-Controls $menu @('tray-menu','tray-app.settings','tray-app.quit','tray-capture.screen')
    if(![TrayProbe]::AppMenu($app.Id,$trayHost,$menu) -or
            $tree['tray-app.settings'].name -cne 'Open settings…' -or
            $tree['tray-app.quit'].name -cne 'Quit Lexift Next' -or
            $tree["tray-$Command"].role -cne 'ControlType.MenuItem'){throw 'wrong tray menu'}
    Invoke-Control $menu "tray-$Command"
    if($Command -ceq 'app.settings'){$script:settings=Wait-Window $settingsTitle}
    else{Confirm-Exit}
    Close-TrayOverflow $opened
    Write-Step "tray-$Command" @{notification=$true;owned_menu=$true}
}

function Stop-PairNext {
    Invoke-CurrentTray 'app.quit'
    $script:stage='next-quit'
    Wait-KeyState 32 $true
    Wait-KeyState 120 $true 2
    Assert-ProcessState
    Write-Step $stage @{tray=$true;exit=$true}
}

function Test-PairPanel{
    $script:stage='next-panel'
    Assert-ProcessState $app.Id
    Set-TestFocus
    [Desktop]::Key($PID,$source.Window,32,18)
    $panel=Wait-Window 'Lexift Next'
    $tree=Wait-Controls $panel @('panel-search','app.settings','app.toggle-theme')
    if(!$tree['panel-search'].focused -or ($null -ne $legacy -and
            [Desktop]::Find($legacy.Id,'Lexift Annotation Preview') -ne [IntPtr]::Zero)){throw 'panel focus or routing'}
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    Wait-TestFocus
    Write-Step $stage @{key='Alt+Space';panel=$true;focus=$true}
}

function Set-PairAppearance{
    $script:stage='next-appearance'
    $tree=Wait-Controls $settings @('nav-appearance','nav-general')
    if(!$tree['nav-appearance'].selected){Invoke-Control $settings 'nav-appearance'}
    foreach($id in 'theme-dark','accent-teal'){
        [void](Wait-Controls $settings @($id))
        Invoke-Control $settings $id
        [void](Wait-Controls $settings @($id) @($id))
    }
    Wait-TestValue 'theme = "dark"'
    Wait-TestValue 'accent = "teal"'
    Invoke-Control $settings 'nav-general'
    Wait-StartupControl $false
    Invoke-Control $settings 'startup'
    Wait-StartupControl $true
    Assert-StartupValue $true
    Write-Step $stage @{dark=$true;teal=$true;startup=$true}
}

function Test-InstalledAbout {
    $script:stage='installed-about'
    if ($Scenario -cne 'A' -or $app.MainModule.FileName -ine $installedExe) {throw 'wrong running product'}
    Assert-Window
    Assert-Installed $current $true
    Invoke-Control $settings 'nav-about'
    $labels=@{'about-project'='Project website';'about-feedback'='Report an issue';'about-license'='License'}
    $page=Wait-Controls $settings @('product-version','about-project','about-feedback','about-license') @('nav-about')
    $shown=$page['product-version'].name
    $entry=Get-Registration
    $exeInfo=[Diagnostics.FileVersionInfo]::GetVersionInfo($installedExe)
    foreach ($value in $version,$current.spec.version,$trusted.next.app.version,$trusted.next.setup.version,
             $entry.DisplayVersion,$exeInfo.FileVersion,$exeInfo.ProductVersion) {
        if (!$value -or $value -cne $shown) {throw 'inconsistent product versions'}
    }
    $bounds=[Desktop]::Client($app.Id,$settings)
    foreach ($key in $labels.Keys) {
        $link=$page[$key]
        if ($link.name -cne $labels[$key] -or !$link.enabled -or !$link.focusable -or
            $link.role -cne 'ControlType.Button' -or $link.x -lt 0 -or $link.y -lt 0 -or
            $link.x+$link.width -gt $bounds.Width -or $link.y+$link.height -gt $bounds.Height) {
            throw 'unexpected About link'
        }
    }
    Assert-Window
    $hash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($shown)))
    Write-Step 'installed-about' @{version_digest=$hash;binary=$current.spec.binary_sha256;
        workspace=$true;registered=$true;file_version=$true;links=3}
}

function Show-AnnotationRow {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $last=$null
    $steady=0
    $scrolled=0
    do{
        Assert-Window
        $client=[Desktop]::Client($app.Id,$settings)
        $tree=Wait-Controls $settings @('annotate-shortcut-record')
        $row=$tree['annotate-shortcut-record']
        $stamp="$($row.x) $($row.y) $($row.width) $($row.height)"
        if($last -ceq $stamp){++$steady}else{$steady=0}
        $last=$stamp
        if($steady -ge 3 -and $row.enabled){
            # Keep room below the recording row for the pending candidate
            # and a registration error when several conflicts are present.
            if($row.y -gt 100 -and $row.y+$row.height -lt $client.Height-175){
                Write-Step 'record-target' @{top=$row.y;bottom=$client.Height-$row.y-$row.height;scrolled=$scrolled}
                return
            }
            if($scrolled -ge 4){throw 'no comfortable recording bounds'}
            $step=if($row.y -le 100){1}else{-1}
            [Desktop]::Wheel($app.Id,$settings,($client.Right-133),($client.Bottom-108),$step)
            ++$scrolled
            $steady=0
        }
        [Threading.Thread]::Sleep(95)
    }while($timer.ElapsedMilliseconds -lt 4800)
    throw 'record target not stable'
}

function Invoke-PairShortcut([ValidateSet('record','apply')][string]$Action){
    $id="annotate-shortcut-$Action"
    if($Action -ceq 'record'){Show-AnnotationRow}
    Assert-Window
    $client=[Desktop]::Client($app.Id,$settings)
    $row=(Wait-Controls $settings @($id))[$id]
    if(!$row.enabled -or $row.height -lt 2){throw 'disabled shortcut control'}
    $x=[int]($client.Left+$row.x+$row.width/2)
    $y=[int]($client.Top+$row.y+$row.height/2)
    # Keep the pointer on the real button through the next rendered state.
    # Moving it to the screenshot margin before the app has processed the
    # press can race input delivery on a software-rendered guest.
    [Desktop]::Move($x,$y)
    [Threading.Thread]::Sleep(115)
    Assert-Window
    $hit=[System.Windows.Automation.AutomationElement]::FromPoint([System.Windows.Point]::new($x,$y))
    $match=$false
    for($depth=0;$depth -lt 4 -and $hit;++$depth){
        if($hit.Current.ProcessId -ne $app.Id){throw 'another process under pointer'}
        if($hit.Current.AutomationId -ceq $id -and $hit.Current.IsEnabled){$match=$true;break}
        $hit=[System.Windows.Automation.TreeWalker]::RawViewWalker.GetParent($hit)
    }
    if(!$match){throw 'unexpected control under pointer'}
    [Desktop]::Click($app.Id,$settings,$x,$y)
    if($Action -ceq 'apply'){return}
    try{
        [void](Wait-Controls $settings @('annotate-shortcut-listening'))
    }catch{
        Write-Step 'record-not-listening' @{present=$lastTree.ContainsKey($id)
            focused=($lastTree.ContainsKey($id) -and $lastTree[$id].focused)
            enabled=($lastTree.ContainsKey($id) -and $lastTree[$id].enabled)}
        throw
    }
    Write-Step 'record-listening' @{hit=$true;mouse=$true}
    [Desktop]::Move(($client.Left+16),($client.Top+40))
}

function Set-PairAnnotation([switch]$Conflict){
    $script:stage='annotation-settings'
    Invoke-Control $settings 'nav-shortcuts'
    $tree=Wait-Controls $settings @('annotate-shortcut-current','annotate-shortcut-record')
    $script:stage='annotation-status'
    if($Conflict){
        $tree=Wait-Controls $settings @('annotate-shortcut-error','annotate-shortcut-retry')
        if(!$tree['annotate-shortcut-retry'].enabled -or $tree['annotate-shortcut-error'].name -cnotmatch 'in use'){
            throw 'conflict feedback'
        }
        Write-Step 'existing-conflict' @{visible=$true;retry=$true}
    }
    if(![Source]::Free(2,120)){throw 'alternate not free'}
    $script:stage='record-annotation'
    Invoke-PairShortcut record
    Send-Key $settings 120 17
    [void](Wait-Controls $settings @('annotate-shortcut-candidate','annotate-shortcut-apply'))
    Invoke-PairShortcut apply
    # Source.Free probes the hotkey by registering it momentarily.
    # Never race that probe against the application's change request.
    Wait-TestValue 'annotation_hotkey = "Ctrl\+F9"'
    Wait-KeyState 120 $false 2
    Wait-Absent $settings @('annotate-shortcut-candidate','annotate-shortcut-error','annotate-shortcut-retry')
    if(!$Conflict -and ![Source]::Free(1,65)){throw 'previous key remained registered'}
    Write-Step 'annotation-rebound' @{recovered=$true;prior_collision=$Conflict.IsPresent}
}

function Assert-PairCandidate {
    $condition=[System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::AutomationIdProperty,'annotate-shortcut-candidate')
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{
        Assert-Window
        try{
            $provider=[System.Windows.Automation.AutomationElement]::FromHandle($settings)
            if($provider.Current.ProcessId -ne $app.Id){throw 'unexpected provider'}
            $fields=$provider.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)
            if($fields.Count -eq 1 -and
                $fields[0].GetCurrentPropertyValue([System.Windows.Automation.ValuePattern]::ValueProperty) -ceq 'Alt+F8'){
                return
            }
        }catch [System.Windows.Automation.ElementNotAvailableException] {}
        [Threading.Thread]::Sleep(35)
    }while($watch.ElapsedMilliseconds -lt 2800)
    throw 'wrong candidate'
}

function Test-PairKeyCollision {
    Invoke-CurrentTray 'app.settings' -Keyboard:($Scenario -ceq 'H')
    $script:stage='pair-collision'
    Invoke-Control $settings 'nav-shortcuts'
    [void](Wait-Controls $settings @('annotate-shortcut-record'))
    $before=Get-PairedFile $configuration
    # A chord already registered by another application is dispatched by
    # Windows to that owner. A collision *during* recording is deterministic
    # when an independent window acquires a free chord after the candidate
    # appears and before Apply. Keep rc.18 running with its own Alt+A too.
    if (![Source]::Free(1,119)){throw 'test chord unavailable'}
    Invoke-PairShortcut record
    Send-Key $settings 119 18
    [void](Wait-Controls $settings @('annotate-shortcut-apply','annotate-shortcut-candidate'))
    Assert-PairCandidate
    $holder=[Source]::new(1,119)
    try{
        Invoke-PairShortcut apply
        $tree=Wait-Controls $settings @('annotate-shortcut-error','annotate-shortcut-candidate','annotate-shortcut-cancel')
        if($tree['annotate-shortcut-error'].name -cnotmatch 'in use|previous shortcut' -or
                (Get-PairedFile $configuration) -cne $before -or [Source]::Free(2,120)){
            throw 'conflict changed settings'
        }
    }finally{$holder.Dispose()}
    Wait-KeyState 119 $true
    Invoke-PairShortcut apply
    Wait-TestValue 'annotation_hotkey = "Alt\+F8"'
    Wait-Absent $settings @('annotate-shortcut-candidate','annotate-shortcut-error')
    Wait-KeyState 119 $false
    Wait-KeyState 120 $true 2
    $script:stage='restore-after-collision'
    Invoke-PairShortcut record
    Send-Key $settings 120 17
    [void](Wait-Controls $settings @('annotate-shortcut-candidate','annotate-shortcut-apply'))
    Invoke-PairShortcut apply
    Wait-TestValue 'annotation_hotkey = "Ctrl\+F9"'
    Wait-KeyState 119 $true
    Wait-KeyState 120 $false 2
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Write-Step 'pair-conflict' @{blocked=$true;old_registration=$true;retained=$true;retry=$true;restored=$true}
}

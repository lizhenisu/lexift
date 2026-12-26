using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.TrayTest

function New-AppProcess {
    $proc = [Diagnostics.Process]::new()
    $proc.StartInfo.FileName = $installedExe
    $proc.StartInfo.WorkingDirectory = $installRoot
    $proc.StartInfo.UseShellExecute = $false
    $proc.StartInfo.CreateNoWindow = $true
    $proc.StartInfo.ArgumentList.Add('--settings')
    $proc.StartInfo.ArgumentList.Add('--en')
    return $proc
}

function Start-VerifiedProcess {
    param([Diagnostics.Process]$Process)
    $image = $installed['lexift-next.exe']
    if ($Process.StartInfo.FileName -cne $installedExe -or
        [Native]::Inspect($installRoot,$true) -cne $installed.root -or
        [Native]::Inspect($installedExe,$false) -cne $image.id) { throw 'app identity' }
    $guard = [IO.File]::Open($installedExe,'Open','Read','Read')
    try {
        if ([Native]::FileIdentity($guard.SafeFileHandle) -cne $image.id -or
            [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($guard)) -cne $image.digest) {
            throw 'app changed before launch'
        }
        if (-not $Process.Start()) { throw 'app did not start' }
    } finally { $guard.Dispose() }
}

function Assert-Window {
    if ($app.HasExited -or -not [Desktop]::Owned($app.Id,$settings) -or [Desktop]::GetForegroundWindow() -ne $settings) {
        throw 'settings not active'
    }
}

function Wait-StartupControl {
    param([bool]$Expected)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $confirmed = $null
    do {
        Assert-Window
        $tree = Wait-Controls $settings @('startup')
        $switch = $tree.startup
        if ($switch.name -cne 'Start Lexift Next at sign-in') { throw 'unexpected startup control' }
        $value = Get-StartupValue
        $commandMatches = if ($Expected) { $value -ceq $startupCommand } else { $null -eq $value }
        $switchMatches = $switch.enabled -and $switch.selected -is [bool] -and $switch.selected -eq $Expected
        if ($commandMatches -and $switchMatches) {
            # The first UIA snapshot can precede the first settled desktop
            # frame. Require the switch bounds and the actual Run value to
            # agree twice. Never click a second time on a failed transition.
            $bounds = @($switch.x, $switch.y, $switch.width, $switch.height) -join ','
            if ($confirmed -ceq $bounds) { return }
            $confirmed = $bounds
            if ([Desktop]::DwmFlush() -ne 0) { throw 'startup presentation failed' }
            [Threading.Thread]::Sleep(200)
            continue
        }
        if ($null -ne $confirmed) { throw 'startup control reverted after observation' }
        [Threading.Thread]::Sleep(40)
    } while ($timer.ElapsedMilliseconds -lt 4500)
    if ($tree.ContainsKey('app-feedback')) { throw 'unexpected startup feedback' }
    if (-not $switch.enabled) { throw 'startup control remained disabled' }
    if ($switchMatches -and !$commandMatches) { throw 'startup registry mismatch' }
    if ($commandMatches -and !$switchMatches) { throw 'startup selection mismatch' }
    throw 'startup setting did not settle'
}

function Start-InstalledApp {
    param([switch]$Restored)
    Assert-ProcessState
    Assert-StartupValue ([bool]$Restored)
    if ($Restored) { Assert-Profile }
    elseif ([Native]::Inspect($profileRoot,$true)) { throw 'profile was not empty' }
    $script:app = New-AppProcess
    $fixture = [Desktop]::PrepareLaunch()
    try {
        Start-VerifiedProcess $app
        [void][Desktop]::AllowSetForegroundWindow($app.Id)
    } finally { [Desktop]::Release($fixture) }
    $script:settings = Wait-Window 'Lexift Next · Settings'
    Assert-ProcessState $app.Id
    $script:trayHost = [TrayProbe]::Host($app.Id)
    if ($trayHost -eq [IntPtr]::Zero) { throw 'no owned tray host' }
    $tree = Wait-Controls $settings @('nav-appearance','nav-general')
    if (-not $tree['nav-appearance'].selected) {
        Assert-Window
        Invoke-Control $settings 'nav-appearance'
    }
    $choices = @('theme-dark','accent-teal')
    if (-not $Restored) {
        Wait-Controls $settings @('theme-system','accent-lavender') @('theme-system','accent-lavender') | Out-Null
        foreach ($id in $choices) {
            Assert-Window
            Invoke-Control $settings $id
            Wait-Controls $settings @($id) @($id) | Out-Null
        }
    }
    Wait-Controls $settings $choices $choices | Out-Null
    Assert-Window
    Invoke-Control $settings 'nav-general'
    Wait-StartupControl ([bool]$Restored)
    if (-not $Restored) {
        # This is the only write to the login preference, through its real UI.
        Assert-StartupValue $false
        Assert-Window
        Invoke-Control $settings 'startup'
        Wait-StartupControl $true
        $script:profileIdentity = [Native]::Inspect($profileRoot,$true)
        if (-not $profileIdentity) { throw 'test profile not created' }
    }
    Assert-StartupValue $true
    Assert-OldState
    Write-Record 'checks.jsonl' @{
        test=$stage; settings_pid=$true; theme='dark'; accent='teal'; startup=$true; restored=[bool]$Restored
    }
}

function Test-DuplicateLaunch {
    Assert-Window
    Assert-ProcessState $app.Id
    $duplicate = New-AppProcess
    try {
        Start-VerifiedProcess $duplicate
        if (-not $duplicate.WaitForExit(5000) -or $duplicate.ExitCode -ne 0) {
            throw 'duplicate did not finish'
        }
    } finally { $duplicate.Dispose() }
    Assert-ProcessState $app.Id
    Assert-Window
    if ([TrayProbe]::Host($app.Id) -ne $trayHost) { throw 'lost original tray host' }
    Write-Record 'checks.jsonl' @{test=$stage; duplicate_exited=$true; original_active=$true}
}

function Stop-InstalledApp {
    Assert-ProcessState $app.Id
    Assert-Window
    if ([TrayProbe]::Host($app.Id) -ne $trayHost -or $trayHost -eq [IntPtr]::Zero) { throw 'wrong tray host' }
    if ([TrayProbe]::Menu($app.Id,$trayHost) -ne [IntPtr]::Zero) { throw 'existing popup' }
    $cursor = [Desktop]::Client($app.Id,$settings)
    [Desktop]::Move(($cursor.Left + 55),($cursor.Top + 75))
    [Native]::MenuFor($app.Id,$trayHost,$settings)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($timer.ElapsedMilliseconds -ge 4000) { throw 'tray popup unavailable' }
        [Threading.Thread]::Sleep(30)
        $menu = [TrayProbe]::Menu($app.Id,$trayHost)
        $kit = [Desktop]::Find($app.Id,'Lexift Next · Menu')
    } until ([TrayProbe]::AppMenu($app.Id,$trayHost,$kit) -or [TrayProbe]::MenuActive($app.Id,$trayHost,$menu))
    [Threading.Thread]::Sleep(180)
    if($kit -ne [IntPtr]::Zero){
        $node=(Wait-Controls $kit @('tray-menu','tray-app.quit','tray-capture.screen'))['tray-app.quit']
        if($node.name -cne 'Quit Lexift Next' -or $node.role -cne 'ControlType.MenuItem' -or
            ![TrayProbe]::AppMenu($app.Id,$trayHost,$kit)){throw 'wrong app menu owner'}
        Invoke-Control $kit 'tray-app.quit'
    }else{
        # The archived alpha installer still uses its system menu.
        if ([TrayProbe]::Label($menu,4) -cne 'Quit Lexift Next') { throw 'wrong menu command' }
        $item = [TrayProbe]::Item($menu,4)
        $x = [int]($item.Left + $item.Width / 2)
        $y = [int]($item.Top + $item.Height / 2)
        if (-not [TrayProbe]::ItemHit($menu,4,$x,$y)) { throw 'blocked menu item' }
        [Desktop]::Move($x,$y)
        [Threading.Thread]::Sleep(45)
        [TrayProbe]::PressItem($app.Id,$trayHost,$menu,4,$x,$y)
    }
    if (-not $app.WaitForExit(6500) -or $app.ExitCode -ne 0) { throw 'app did not exit cleanly' }
    $app.Dispose()
    $script:app = $null
    Assert-ProcessState
    Assert-StartupValue $true
    Write-Record 'checks.jsonl' @{test=$stage; tray_owner=$true; native_quit=$true; kit_menu=($kit -ne [IntPtr]::Zero); registered_menu_callback=$true}
}

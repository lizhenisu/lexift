using namespace Lexift.Appearance
using namespace Lexift.TrayTest
using namespace Lexift.Coexist

function Write-Step {
    param([string]$Name,[hashtable]$Details)
    Write-Record 'events.jsonl' ([ordered]@{
        order = $order
        elapsed_ms = $clock.ElapsedMilliseconds
        action = $Name
        checks = $Details
    })
}

function Initialize-Pair {
    $script:stage = 'isolated-profiles'
    $script:pairId = [Guid]::NewGuid().ToString('N')
    $script:identity = "pair-$pairId"
    $script:oldDirectory = Join-Path $base "runs/$pairId"
    $script:directory = Join-Path $root "target/m3/profiles/$identity"
    foreach ($d in $oldDirectory,$directory) {
        Assert-LocalArtifact $d
        if (Test-Path -LiteralPath $d) { throw 'test directory exists' }
        New-Item -Path $d -ItemType Directory | Out-Null
    }
    $script:oldProgram = Join-Path $oldDirectory 'lexift-coexist-rc18.exe'
    [IO.File]::Copy($companion,$oldProgram,$false)
    if ((Get-PairHash $oldProgram) -ne $stamp.legacy_sha256) { throw 'companion copy mismatch' }
    [IO.File]::WriteAllText((Join-Path $oldDirectory 'permit'),$pairId)
    $script:configuration = Join-Path $directory 'config.toml'
    $script:oldConfiguration = Join-Path $oldDirectory 'config.toml'
    $script:nextHistory = Join-Path $directory 'recent.sqlite3'
    $script:shortcut = if ($order -eq 'old-first') { 'Alt+A' } else { 'Alt+Space' }
    $text = @"
version = 1
language = "en"
theme = "light"
accent = "lavender"
hotkey = "$shortcut"
first_tip_shown = true
show_recent = true
recent_limit = 5
"@
    [IO.File]::WriteAllText($configuration,$text)
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    $script:nextInitial = Get-PairHash $configuration
    Write-Step 'profiles' @{id=$pairId; next_sha256=$nextInitial; key=$shortcut}
}

function New-PairProcess {
    param([ValidateSet('legacy','next')][string]$Edition,[switch]$Duplicate)
    $script:stage = "launch-$Edition"
    $old = $Edition -eq 'legacy'
    $exe = if ($old) { $oldProgram } else { $executable }
    $expected = if ($old) { $stamp.legacy_sha256 } else { $nextHash }
    if ((Get-PairHash $exe) -ne $expected) { throw 'executable changed' }
    $homePath = Join-Path $oldDirectory "$Edition-home"
    Assert-LocalArtifact $homePath
    [IO.Directory]::CreateDirectory($homePath) | Out-Null
    $proc = [Diagnostics.Process]::new()
    $info = $proc.StartInfo
    $info.UseShellExecute = $false
    $info.FileName = $exe
    $info.WorkingDirectory = $homePath
    $info.CreateNoWindow = $true
    $info.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $info.RedirectStandardError = $true
    $info.RedirectStandardOutput = $true
    $info.Environment.Clear()
    foreach ($name in 'SYSTEMROOT','WINDIR','SYSTEMDRIVE','PROCESSOR_ARCHITECTURE','NUMBER_OF_PROCESSORS') {
        $value = [Environment]::GetEnvironmentVariable($name)
        if ($value) { $info.Environment[$name] = $value }
    }
    $info.Environment['PATH'] = [Environment]::SystemDirectory
    foreach ($name in 'APPDATA','LOCALAPPDATA','USERPROFILE','HOME','TEMP','TMP') {
        $info.Environment[$name] = $homePath
    }
    if ($old) {
        $info.ArgumentList.Add('--coexist')
        $info.Environment['LEXIFT_PAIR_ID'] = $pairId
        if ($Duplicate) { $info.Environment['LEXIFT_PAIR_PRIMARY'] = $legacy.Id.ToString() }
    } else {
        foreach ($value in '--test-profile',$identity,'--en') { $info.ArgumentList.Add($value) }
        if ($Duplicate) { $info.ArgumentList.Add('--settings') } else { $info.ArgumentList.Add('--background') }
    }
    Set-TestFocus
    try {
        if ([TrayProbe]::Shell($true) -ne [IntPtr]::Zero) {
            # A previously dismissed topmost popup can leave the overflow
            # window behind. Click only the controlled foreground client.
            $bounds = [Desktop]::Client($PID,$source.Window)
            [Desktop]::Click($PID,$source.Window,($bounds.Left+30),($bounds.Top+20))
            [Threading.Thread]::Sleep(200)
            if ([TrayProbe]::Shell($true) -ne [IntPtr]::Zero) { throw 'notification overflow still open' }
        }
        [Threading.Thread]::Sleep(160)
        Wait-TestFocus
        if (-not $proc.Start()) { throw 'process start failed' }
        # Never persist or include child output in test diagnostics.
        $null = $proc.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
        $null = $proc.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        if (-not $Duplicate) { [void][Desktop]::AllowSetForegroundWindow($proc.Id) }
        return $proc
    } catch {
        try { if (-not $proc.HasExited) { $proc.Kill(); [void]$proc.WaitForExit(3000) } } catch {}
        $proc.Dispose()
        throw
    }
}

function Start-OldProcess {
    param([switch]$Collision)
    if ($null -ne $legacy) { throw 'old process already owned' }
    $script:legacy = New-PairProcess legacy
    $script:stage = 'legacy-native-ready'
    $file = Join-Path $oldDirectory "$($legacy.Id).ready"
    $script:legacyKey = -not $Collision
    $expected = if ($legacyKey) { 'registered' } else { 'unavailable' }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($legacy.HasExited) {
            Write-Step $stage @{exit_code=$legacy.ExitCode}
            throw 'legacy ended before native ready'
        }
        $script:legacyHost = [LegacyTray]::Host($legacy.Id)
        if ($legacyHost -ne [IntPtr]::Zero -and [IO.File]::Exists($file)) {
            # create_new protects against stale PID reuse. The writer may
            # still be flushing its first and only write on this iteration.
            try { $status = [IO.File]::ReadAllText($file) }
            catch [IO.IOException] { $status = '' }
            if ($status.Length -gt 0) {
                if ($status -cne $expected) { throw 'legacy hotkey status mismatch' }
                Wait-TestFocus
                Write-Step 'legacy-ready' @{key='Alt+A'; registered=$legacyKey; tray=$true; passive=$true}
                return
            }
        }
        [Threading.Thread]::Sleep(40)
    } while ($timer.ElapsedMilliseconds -lt 10000)
    throw 'legacy fixture did not publish native ready'
}

function Start-NextProcess {
    param([switch]$Collision)
    if ($null -ne $app) { throw 'next process already owned' }
    $script:app = New-PairProcess next
    $script:stage = 'next-native-ready'
    $file = Join-Path $directory 'ready'
    $script:hotkeyActive = -not $Collision
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) {
            Write-Step $stage @{exit_code=$app.ExitCode}
            throw 'next exited before native ready'
        }
        $script:trayHost = [TrayProbe]::Host($app.Id)
        if ($trayHost -ne [IntPtr]::Zero -and [TrayProbe]::Registered($app.Id,$trayHost).Width -gt 0) {
            $published = [IO.File]::Exists($file) -and [IO.File]::ReadAllText($file) -ceq $app.Id.ToString()
            if ($Collision -and $published) { throw 'unexpected next key claim' }
            # On conflict the tray is usable, but "ready" requires both entries.
            if ($published -or ($Collision -and $timer.ElapsedMilliseconds -gt 550)) {
                Wait-TestFocus
                Write-Step 'next-ready' @{key=$shortcut; healthy_marker=$published; tray=$true; passive=$true}
                return
            }
        }
        [Threading.Thread]::Sleep(35)
    } while ($timer.ElapsedMilliseconds -lt 8500)
    throw 'next native shell not ready'
}

function Assert-BothBackground {
    $script:stage = 'independent-hosts'
    if ($app.HasExited -or $legacy.HasExited -or $legacy.Id -eq $app.Id -or $legacyHost -eq $trayHost -or
        [LegacyTray]::Host($legacy.Id) -ne $legacyHost -or [TrayProbe]::Host($app.Id) -ne $trayHost -or
        [LegacyTray]::Bounds($legacy.Id,$legacyHost).Width -le 0 -or
        [TrayProbe]::Registered($app.Id,$trayHost).Width -le 0) { throw 'expected two distinct registered icons' }
    foreach ($title in 'Lexift','Lexift Settings','Lexift Annotation Preview') {
        if ([Desktop]::Find($legacy.Id,$title) -ne [IntPtr]::Zero) { throw 'legacy unexpectedly visible' }
    }
    foreach ($title in 'Lexift Next',$settingsTitle) {
        if ([Desktop]::Find($app.Id,$title) -ne [IntPtr]::Zero) { throw 'next unexpectedly visible' }
    }
}

function Test-Duplicate {
    param([ValidateSet('legacy','next')][string]$Edition)
    Assert-BothBackground
    $child = New-PairProcess $Edition -Duplicate
    try {
        $script:stage = "duplicate-$Edition"
        if (-not $child.WaitForExit(4000) -or $child.ExitCode -ne 0) { throw 'duplicate failed to exit normally' }
        if ($Edition -eq 'legacy' -and [IO.File]::Exists((Join-Path $oldDirectory "$($child.Id).ready"))) {
            throw 'duplicate legacy instance reached initialization'
        }
        [Threading.Thread]::Sleep(150)
        Wait-TestFocus
        Assert-BothBackground
        Write-Step "duplicate-$Edition" @{silent=$true; original_hosts=$true; controlled_focus=$true}
    } finally { Close-PairChild $child }
}

function Close-PairChild {
    param([Diagnostics.Process]$Child)
    if ($null -eq $Child) { return }
    try {
        if (-not $Child.HasExited) {
            # Never find or terminate processes by image name, PID or process tree.
            $Child.Kill()
            if (-not $Child.WaitForExit(3500)) { throw 'test child did not retire' }
        }
    } finally { $Child.Dispose() }
}

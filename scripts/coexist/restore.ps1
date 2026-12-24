#Requires -Version 7.4

# Independent F-09 run. The standard coexistence tests and every provenance,
# process, tray, keyboard and no-user-profile guard remain unchanged.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [ValidateSet('Both','Legacy','Next')][string]$Edition='Both',
    [switch]$LegacyRefocusProbe,
    [switch]$BusyAnnotation,
    [switch]$ProtectSample,
    [switch]$Desktop
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if ($LegacyRefocusProbe -and $Edition -eq 'Next') {throw 'legacy probe requires the legacy application'}
if (!$Desktop) {throw 'use -Desktop only on an exclusive test desktop'}
. (Join-Path $PSScriptRoot 'load.ps1')
Add-Type -Path (Join-Path $PSScriptRoot 'RestoreWindow.cs')
$executable=[IO.Path]::GetFullPath($Binary,$root)
$stamp=Confirm-PairBuild
$nextHash=Confirm-NextBuild
$run=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $base "restore/$run"
Assert-LocalArtifact $evidence
if (Test-Path -LiteralPath $evidence) {throw 'restore evidence collision'}
New-Item -ItemType Directory -Path $evidence | Out-Null
Assert-LocalArtifact $evidence
Write-Host "Evidence target/m7/legacy/restore/$run"

$script:app=$null
$script:legacy=$null
$script:legacyKey=$false
$script:legacyHost=[IntPtr]::Zero
$script:trayHost=[IntPtr]::Zero
$script:hotkeyActive=$false
$script:source=$null
$script:stage='preflight'
$script:settingsTitle='Lexift Next · Settings'
$script:locale='en'
$script:Conflict=$false
$script:reserved=$false
$script:lastTree=@{}
$script:order='next-first'
$uiaCache=New-Cache
$clock=[Diagnostics.Stopwatch]::StartNew()
$cursor=$null
$groups=0
$selected=$Edition.ToLowerInvariant()

# No Alt+A is ever dispatched by the restore suite. This independent
# conflict case only observes availability and the private child's own
# ready marker. A newly free key invalidates this run.
function Assert-RestoreKeys([string]$Step) {
    foreach ($name in 'Ctrl+F9','Alt+Space') {Assert-KeyFree $name}
    if (!$BusyAnnotation) {Assert-KeyFree 'Alt+A';return}
    Assert-AnnotationConflict $Step
}

function Assert-AnnotationConflict([string]$Step) {
    if (!$BusyAnnotation) {return}
    $script:stage="busy-annotation-$Step"
    if ([Lexift.Background.Source]::Free(1,65)) {throw 'external shortcut changed'}
    Write-Step "alt-a-$Step" @{busy=$true}
}

function Confirm-RestoreConfig([string]$Label) {
    Compare-Configuration $Label -AfterChange
    if ((Get-PairHash $configuration) -cne $baselineNext -or
        (Get-PairHash $oldConfiguration) -cne $oldInitial -or
        (Get-PairHash $oldProgram) -ne $stamp.legacy_sha256 -or
        (Get-PairHash $executable) -ne $nextHash) {throw 'changed settings or binary'}
}

function Open-RestoreSettings([bool]$Old,[string]$Reason,[object]$Expected=$null) {
    $script:stage="settings-request-$Reason"
    if ($Expected) {$Expected.Check($Reason -ceq 'minimized')}
    if ($Old) {
        Invoke-LegacyMenu Settings
        $window=Wait-LegacyWindow Settings
        $child=$legacy
    } else {
        Invoke-NextNotification 2
        $window=Wait-Window $settingsTitle
        $child=$app
    }
    $script:stage="settings-identity-$Reason"
    if ($Expected) {
        if ($window -ne $Expected.Window) {throw 'settings handle changed'}
        $owner=$Expected
    } else {
        if ($child -isnot [Diagnostics.Process] -or $window -isnot [IntPtr]) {throw 'settings handle type'}
        $owner=[Lexift.Coexist.RestoreWindow]::new($child,$window,$Old)
    }
    $owner.Check($false)
    if (![Lexift.Coexist.LegacyTray]::IsOwnedRole($child.Id,$window,$true)) {throw 'settings shell role'}
    $script:stage="settings-after-overflow-$Reason"
    $expanded=($pairOverflow -ne [IntPtr]::Zero)
    $before=[Lexift.Coexist.RestoreWindow]::InputTick()
    $shell=[Lexift.TrayTest.TrayProbe]::Shell($false)
    Close-PairOverflow
    $latency=[Diagnostics.Stopwatch]::StartNew()
    while ([Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $window -and $latency.ElapsedMilliseconds -lt 375) {
        [Threading.Thread]::Sleep(24)
    }
    $front=[Lexift.Appearance.Desktop]::GetForegroundWindow()
    Write-Record 'overflow.jsonl' @{case=$case;prior=$Reason;foreground_before=$true;expanded=$expanded;
        same_after=($front -eq $window);empty=($front -eq [IntPtr]::Zero);waited=$latency.ElapsedMilliseconds;
        shell=($front -eq [Lexift.TrayTest.TrayProbe]::Shell($false));same_process=[Lexift.Appearance.Desktop]::Owned($child.Id,$front)}
    if ($expanded -and $front -ne $window -and $front -eq $shell -and
        [Lexift.TrayTest.TrayProbe]::Shell($false) -eq $shell) {
        $owner.ReturnAfterCleanup($shell,$before)
    }
    $owner.Check($false)
    Write-Record 'requests.jsonl' @{case=$case;prior=$Reason;unique=$true;foreground=$true;
        reuse=[bool]$Expected;iconic_before=($Reason -ceq 'minimized')}
    return $owner
}

function Close-RestoreSettings([bool]$Old,[Lexift.Coexist.RestoreWindow]$Owner,[string]$Reason) {
    $script:stage="settings-close-$Reason"
    $Owner.Check($false)
    if ($Old) {
        [Lexift.Appearance.Desktop]::Close($legacy.Id,$Owner.Window)
        Wait-LegacyWindow Settings -Closed
    } else {
        [Lexift.Appearance.Desktop]::Close($app.Id,$Owner.Window)
        Wait-Window $settingsTitle -Closed
    }
    # A release-era Slint host may keep a hidden native window. Report that
    # explicitly. The current settings HWND must actually retire.
    $destroyed=$Owner.Closed(!$Old)
    Write-Record 'closures.jsonl' @{case=$case;reason=$Reason;destroyed=$destroyed;visible=0;minimized=0}
    Assert-BothBackground
}

function Save-RestoreClient([bool]$Old,[Lexift.Coexist.RestoreWindow]$Owner,$Display,
    [string]$Name,[long]$RestoreUs=0) {
    $script:stage="settings-client-$Name"
    $window=$Owner.Window
    # Save-Client is scoped to the dynamically bound $app. Only a verified
    # owned child is bound in this local function scope.
    if ($Old) {$app=$legacy}
    $Owner.Check($false)
    if (!$Old) {
        Wait-Controls $window @('nav-appearance','theme-light','theme-dark','theme-system','accent-lavender') @(
            'theme-dark','accent-lavender'
        ) | Out-Null
    }
    [Threading.Thread]::Sleep(480)
    [void][Lexift.Appearance.Desktop]::DwmFlush()
    $client=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
    if (![Lexift.Coexist.LegacyTray]::IsOwnedRole($app.Id,$window,$true) -or !$Display.Work.Contains($client) -or
        [Lexift.Appearance.Desktop]::GetDpiForWindow($window) -ne $Display.Dpi) {throw 'wrong work area or window'}
    $stem="$case-$Name"
    $picture=Join-Path $evidence "$stem.png"
    Assert-LocalArtifact $picture
    if (Test-Path -LiteralPath $picture) {throw 'image collision'}
    $photo=$null
    $back=[IntPtr]::Zero
    $tick=[Lexift.Coexist.RestoreWindow]::InputTick()
    try {
        if ($ProtectSample) {
            try {[Lexift.Appearance.Desktop]::EnsureClear($app.Id,$window,$client)}
            catch {
                if ($_.Exception.GetBaseException().Message -cne 'another window obscures the capture') {throw}
                $photo=$Owner.ProtectSample($tick)
            }
        }
        $back=[Lexift.Appearance.Desktop]::Backdrop($window,$client)
        [Threading.Thread]::Sleep(90)
        [void][Lexift.Appearance.Desktop]::DwmFlush()
        # Never sample while a Shell flyout, tooltip or another window
        # overlaps the client. Recheck the entire identity on each wait.
        $clear=[Diagnostics.Stopwatch]::StartNew()
        do {
            $Owner.Check($false)
            try {
                [Lexift.Appearance.Desktop]::EnsureClear($app.Id,$window,$client)
                break
            } catch {
                if ($clear.ElapsedMilliseconds -gt 2800 -or
                    $_.Exception.GetBaseException().Message -cne 'another window obscures the capture') {throw}
                [Threading.Thread]::Sleep(90)
            }
        } while ($true)
        if (![Lexift.TrayTest.TrayProbe]::Shielded($window,$back,$client)) {throw 'unshielded owned area'}
        Save-Client $window $stem | Out-Null
        $Owner.Check($false)
        [Lexift.Appearance.Desktop]::EnsureClear($app.Id,$window,$client)
        if (![Lexift.TrayTest.TrayProbe]::Shielded($window,$back,$client)) {throw 'backing changed'}
    } finally {
        try {if ($back -ne [IntPtr]::Zero) {[Lexift.Appearance.Desktop]::Release($back)}}
        finally {if ($null -ne $photo) {$photo.Dispose()}}
    }
    $Owner.Check($false)
    if (![Lexift.Coexist.LegacyTray]::IsOwnedRole($app.Id,$window,$true)) {throw 'settings shell role'}
    Write-Record 'frames.jsonl' @{case=$case;name=$Name;dpi=[int]$Display.Dpi;width=$client.Width;height=$client.Height;
        protected_sample=($null -ne $photo);ordinary_role_after=$true;restore_us=$RestoreUs;foreground=$true;unique=$true;role=$true;shielded=$true;
        appearance_checked=(!$Old);sha256=(Get-PairHash $picture)}
}

function Set-RestoreDisplay([Lexift.Coexist.RestoreWindow]$Owner,[Diagnostics.Process]$Child,$Display,[string]$Phase) {
    # Do not move other applications or read any pixels to find a free
    # location. Try the centered placement first and then equal-sized slots
    # within this same display. Never reposition during restore or reuse.
    $script:stage="settings-placement-$Phase"
    $work=$Display.Work
    $w=[Math]::Min($work.Width,$Display.Scale(960))
    $h=[Math]::Min($work.Height,$Display.Scale(660))
    $tick=[Lexift.Coexist.RestoreWindow]::InputTick()
    foreach ($slot in 0,1,2,3,4) {
        $Owner.Check($false)
        if ($Child.HasExited -or [Lexift.Coexist.RestoreWindow]::InputTick() -ne $tick) {
            throw 'input changed during placement'
        }
        $placement=$Display
        if ($slot) {
            $box=[Lexift.Appearance.Desktop+Rect]::new()
            $box.Left=if ($slot -in 1,3) {$work.Left} else {$work.Right-$w}
            $box.Top=if ($slot -le 2) {$work.Top} else {$work.Bottom-$h}
            $box.Right=$box.Left+$w
            $box.Bottom=$box.Top+$h
            $placement=[Lexift.Appearance.Desktop+Display]::new()
            $placement.Work=$box
            $placement.Primary=$Display.Primary
            $placement.Dpi=$Display.Dpi
        }
        [Lexift.Appearance.Desktop]::Place($Child.Id,$Owner.Window,$placement,960,660)
        [Threading.Thread]::Sleep(320)
        $Owner.Check($false)
        $client=[Lexift.Appearance.Desktop]::Client($Child.Id,$Owner.Window)
        if (!$Display.Work.Contains($client) -or
            [Lexift.Appearance.Desktop]::GetDpiForWindow($Owner.Window) -ne $Display.Dpi) {
            throw 'wrong work area or window'
        }
        $blocked=$false
        try { [Lexift.Appearance.Desktop]::EnsureClear($Child.Id,$Owner.Window,$client) }
        catch {
            if ($_.Exception.GetBaseException().Message -cne 'another window obscures the capture') {throw}
            if (!$ProtectSample -or $slot -ne 4) {continue}
            $blocked=$true
        }
        Write-Record 'placement.jsonl' @{case=$case;phase=$Phase;slot=$slot;source_dpi=$Display.Dpi;
            size=@($client.Width,$client.Height);verified=$true;blocked=$blocked}
        return
    }
    throw 'another window obscures the capture'
}

function Measure-NativeRestore([Lexift.Coexist.RestoreWindow]$Owner,[Diagnostics.Process]$Child) {
    $script:stage='settings-restore-grant'
    $Owner.Check($true)
    # A taskbar invocation has activation permission. A background test
    # controller must first hold foreground on its own synthetic source.
    Set-TestFocus
    if ($Child.HasExited -or ![Lexift.Appearance.Desktop]::AllowSetForegroundWindow($Child.Id)) {
        throw 'no activation grant'
    }
    $script:stage='settings-native-restore'
    $before=[Lexift.Coexist.RestoreWindow]::InputTick()
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $assisted=$false
    try {
        $us=$Owner.Restore()
    } catch {
        if (!$LegacyRefocusProbe -or !$old -or $Child.Id -ne $legacy.Id -or
            $_.Exception.GetBaseException().Message -cne 'restore without foreground') {throw}
        $script:stage='old-restore-diagnostic'
        $Owner.RecoverLegacy($source.Window,$before)
        $assisted=$true
        $us=[long]($timer.Elapsed.Ticks/10)
    }
    $Owner.Check($false)
    Write-Record 'restore.jsonl' @{case=$case;assisted=$assisted;elapsed_us=$us;foreground=$true;
        dpi=[Lexift.Appearance.Desktop]::GetDpiForWindow($Owner.Window)}
    return $us
}

function Test-RestoreCase([string]$Product,[int]$Dpi) {
    $old=$Product -ceq 'legacy'
    $case="$Product-$Dpi"
    $script:currentCase=$case
    $initialDisplay=$displays | Where-Object Dpi -eq $Dpi
    $away=$displays | Where-Object Dpi -ne $Dpi
    Assert-BothBackground
    Confirm-RestoreConfig "$case-before"
    if ($old) {$prior=Get-NextSnapshot}
    $child=if ($old) {$legacy} else {$app}
    $owner=Open-RestoreSettings $old 'initial'
    Set-RestoreDisplay $owner $child $initialDisplay 'initial'
    Save-RestoreClient $old $owner $initialDisplay 'initial'
    $script:stage='settings-minimize'
    $owner.Minimize()
    $elapsed=Measure-NativeRestore $owner $child
    Save-RestoreClient $old $owner $initialDisplay 'native' $elapsed
    # First re-request the visible restored window, then re-request it while
    # minimized. Neither request may create a second caption or change HWND.
    [void](Open-RestoreSettings $old 'visible' $owner)
    Save-RestoreClient $old $owner $initialDisplay 'visible'
    $script:stage='settings-minimize-for-menu'
    $owner.Minimize()
    [void](Open-RestoreSettings $old 'minimized' $owner)
    Save-RestoreClient $old $owner $initialDisplay 'minimized'
    $script:stage='settings-other-screen'
    Set-RestoreDisplay $owner $child $away 'away'
    Save-RestoreClient $old $owner $away 'away'
    $owner.Minimize()
    $elapsed=Measure-NativeRestore $owner $child
    Save-RestoreClient $old $owner $away 'away-native' $elapsed
    $script:stage='settings-return'
    Set-RestoreDisplay $owner $child $initialDisplay 'return'
    Save-RestoreClient $old $owner $initialDisplay 'return'
    Close-RestoreSettings $old $owner 'initial'
    $reopened=Open-RestoreSettings $old 'reopen'
    Set-RestoreDisplay $reopened $child $initialDisplay 'reopen'
    Save-RestoreClient $old $reopened $initialDisplay 'reopen'
    Close-RestoreSettings $old $reopened 'reopen'
    if ($old) {Assert-Snapshot $prior "$case-isolated"}
    Confirm-RestoreConfig "$case-after"
}

$script:currentCase='setup'
$previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
try {
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    if ($displays.Count -ne 2 -or 96 -notin $displays.Dpi -or 120 -notin $displays.Dpi) {
        throw 'requires 96 and 120 DPI'
    }
    Assert-RestoreKeys 'before'
    $script:source=[Lexift.Background.Source]::new()
    Initialize-Pair
    if ([IO.File]::Exists($oldConfiguration)) {throw 'preexisting old settings'}
    Write-Record 'session.json' @{schema=4;protect_sample=$ProtectSample.IsPresent;busy_annotation=$BusyAnnotation.IsPresent;edition=$selected;fresh=$true;id=$pairId;legacy_refocus_probe=$LegacyRefocusProbe.IsPresent;
        legacy_revision=$stamp.commit;legacy_sha256=$stamp.legacy_sha256;next_sha256=$nextHash;
        build=(Get-PairHash (Join-Path $base 'verified.json'));legacy_fixture=$true;next_native=$true;
        formal_install=$false;system_data=$false;clipboard=$false;network=$false}
    $client=[Lexift.Appearance.Desktop]::Client($PID,$source.Window)
    [Lexift.Appearance.Desktop]::Move(($client.Left+35),($client.Top+25))
    Start-NextProcess
    Wait-KeyState 32 $false
    Assert-AnnotationConflict 'before-legacy'
    Start-OldProcess -Collision:$BusyAnnotation
    $oldInitial=Get-PairHash $oldConfiguration
    Wait-KeyState 65 $false
    Assert-AnnotationConflict 'started'
    Assert-BothBackground
    Compare-Configuration 'independent-start' -BeforeChange
    Test-Duplicate next
    Test-Duplicate legacy
    # Original isolated setup only. No Slint setting is edited. Match the
    # old English dark theme and keep the exact exit assertions unchanged.
    Set-NextKey 'Ctrl+F9'
    Test-NextPanel -ChangeTheme
    Wait-TestValue 'theme = "dark"'
    $baselineNext=Get-PairHash $configuration
    Confirm-RestoreConfig 'measurement-start'
    foreach ($dpi in 96,120) {
        $sides=if ($dpi -eq 96) {'legacy','next'} else {'next','legacy'}
        foreach ($product in $sides) {
            if ($selected -ne 'both' -and $product -ne $selected) {continue}
            Test-RestoreCase $product $dpi
            ++$groups
            Write-Host "Captured $product $dpi"
        }
    }
    $script:currentCase='shutdown'
    Confirm-RestoreConfig 'measurement-end'
    Assert-BothBackground
    Assert-AnnotationConflict 'measured'
    Stop-OldProcess
    Assert-AnnotationConflict 'legacy-exit'
    Stop-NextProcess
    Assert-RestoreKeys 'after'
    Confirm-RestoreConfig 'clean-exit'
    $script:stage='settings-storage'
    $savedTemp=$env:TEMP
    $savedTmp=$env:TMP
    try {
        $env:TEMP=$oldDirectory
        $env:TMP=$oldDirectory
        $raw=& python -I -B (Join-Path $PSScriptRoot 'assertions.py') $pairId $shortcut
        if ($LASTEXITCODE -ne 0) {throw 'isolated storage check'}
        $accounting=$raw|ConvertFrom-Json -AsHashtable
    } finally {
        $env:TEMP=$savedTemp
        $env:TMP=$savedTmp
    }
    Write-Record 'result.json' @{status='captured';groups=$groups;released=$true;accounting=$accounting;
        settings_unchanged=$true;legacy_config=$oldInitial;next_config=$baselineNext;
        images='pending';visual_review='separate';installed_legacy=$false}
    Write-Host "Review with python -I -B scripts/coexist/restore_checks.py $run"
} catch {
    # No text from a process, Shell item, exception or user file enters logs.
    $details=[ordered]@{stage=$stage;case=$currentCase;completed=$groups;kind=$_.Exception.GetBaseException().GetType().Name}
    $known=$_.Exception.GetBaseException().Message
    if ($known -cin 'requested key already owned','unexpected process exit','wrong settings instance or focus',
        'retired during transition','window hidden','input changed during placement','iconic state mismatch','legacy activation denied','restore without foreground','minimize not dispatched','restore not dispatched','settings handle changed',
        'settings did not retire','settings shell role','shell cleanup focus','capture protection unavailable','capture protection not retired','settings handle type','external shortcut changed','unowned settings','wrong work area or window','unshielded owned area',
        'another window obscures the capture','backing changed','composition fence',
        'native foreground window timeout','legacy window or role mismatch','changed settings or binary') {
        $details.category=$known
    }
    if ($_.InvocationInfo.ScriptName -and [IO.Path]::GetFileName($_.InvocationInfo.ScriptName) -ceq 'restore.ps1') {
        $details.line=$_.InvocationInfo.ScriptLineNumber
    }
    Write-Record 'failure.json' $details
    throw "Settings restore failed during $stage in $currentCase"
} finally {
    try {
        try {Close-PairChild $app}
        finally {Close-PairChild $legacy}
    } finally {
        try {
            try {Close-PairOverflow}
            finally {if ($null -ne $source) {$source.Dispose()}}
        } finally {
            if ($null -ne $cursor) {[Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y)}
            [Lexift.Appearance.Desktop]::RestoreCoordinates($previous)
        }
    }
}

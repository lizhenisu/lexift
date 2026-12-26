#Requires -Version 7.4
using namespace System.Drawing
using namespace System.Drawing.Imaging
using namespace System.Runtime.InteropServices

[CmdletBinding(DefaultParameterSetName='Inspect')]
param(
    [Parameter(Mandatory,ParameterSetName='Inspect')][string]$Setup,
    [Parameter(Mandatory,ParameterSetName='Inspect')][ValidateSet('en','zh')][string]$Language,
    [ValidateSet('Both','96','120')][string]$Dpi='Both',
    [Parameter(Mandatory,ParameterSetName='Check')][switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'load.ps1')
Add-Type -Path (Join-Path $PSScriptRoot 'Wizard.cs'),(Join-Path $PSScriptRoot 'WizardFrame.cs')
if ($Check) {
    Write-Host 'Compiled isolated wizard inspection and in-memory redaction helpers'
    return
}
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence = $root
foreach ($part in 'target','m7','installation',$run) {
    $evidence = Join-Path $evidence $part
    if ([Lexift.Installation.Native]::Inspect($evidence,$true)) {
        if ($part -eq $run) { throw 'evidence collision' }
    } else {
        New-Item -ItemType Directory -Path $evidence | Out-Null
        if (-not [Lexift.Installation.Native]::Inspect($evidence,$true)) { throw 'unsafe evidence location' }
    }
}
Write-Host "Evidence target/m7/installation/$run"

function Save-WizardFrame {
    param([string]$Page)
    $wndDpi = [Lexift.Appearance.Desktop]::GetDpiForWindow($wizard)
    $frame = [Lexift.Installation.Wizard]::Render($app.Id,$wizard,$Page,$zh,$installRoot,$screen.Dpi,$wndDpi)
    if (($Page -eq 'directory') -ne ($frame.MaskWidth -gt 0 -and $frame.MaskHeight -gt 0)) { throw 'mask' }
    $format = [PixelFormat]::Format32bppRgb
    $bitmap = [Bitmap]::new($frame.Width,$frame.Height,$format)
    try {
        $size = [Rectangle]::new(0,0,$frame.Width,$frame.Height)
        $bits = $bitmap.LockBits($size,[ImageLockMode]::WriteOnly,$format)
        try {
            if ($bits.Stride -ne 4*$frame.Width) { throw 'pixel stride' }
            [Marshal]::Copy($frame.Pixels,0,$bits.Scan0,$frame.Pixels.Length)
        } finally { $bitmap.UnlockBits($bits) }
        $path = Join-Path $evidence "$Language-$($screen.Dpi)-$Page.png"
        $stream = [IO.File]::Open($path,'CreateNew','Write','None')
        try { $bitmap.Save($stream,[ImageFormat]::Png) } finally { $stream.Dispose() }
    } finally { $bitmap.Dispose() }
    $client = [Lexift.Appearance.Desktop]::Client($app.Id,$wizard)
    Write-Record 'checks.jsonl' @{
        page=$Page; display_dpi=$screen.Dpi; window_dpi=$wndDpi; width=$client.Width; height=$client.Height
        render_width=$frame.Width; render_height=$frame.Height; controls=$frame.Controls
        mask_width=$frame.MaskWidth; mask_height=$frame.MaskHeight; own_client_only=$true
        illustration_gap=$frame.ArtworkGap
    }
}

function Close-Wizard {
    if (-not [Lexift.Installation.Wizard]::Cancel($app.Id,$wizard)) { throw 'cannot cancel' }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $confirmed = $false
    do {
        if ($timer.ElapsedMilliseconds -ge 6500) { throw 'cancellation timeout' }
        if (-not $confirmed -and -not $app.HasExited) {
            $confirmed = [Lexift.Installation.Wizard]::ConfirmCancel($app.Id,$wizard)
        }
    } until ($app.WaitForExit(40))
    if (-not $confirmed -or $app.ExitCode -ne 1) { throw 'unexpected cancellation' }
    Write-Record 'checks.jsonl' @{page='cancel'; display_dpi=$screen.Dpi; confirmed=$true; code=$app.ExitCode}
}

function Inspect-Wizard {
    Assert-EmptyState
    Assert-OldState
    $script:stage = 'launch'
    $app = [Diagnostics.Process]::new()
    $app.StartInfo.FileName = $package.path
    $app.StartInfo.WorkingDirectory = $evidence
    $app.StartInfo.UseShellExecute = $false
    $app.StartInfo.CreateNoWindow = $true
    $wizard = [IntPtr]::Zero
    $started = $false
    $closing = $false
    try {
        $guard = [IO.File]::Open($package.path,'Open','Read','Read')
        try {
            if ([Lexift.Installation.Native]::Inspect($package.path,$false) -cne $package.identity -or
                [Lexift.Installation.Native]::FileIdentity($guard.SafeFileHandle) -cne $package.identity -or
                [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($guard)) -cne $package.digest) {
                throw 'installer identity'
            }
            $fixture = [Lexift.Appearance.Desktop]::PrepareLaunch()
            try {
                $started = $app.Start()
                if (-not $started) { throw 'launch failed' }
                [void][Lexift.Appearance.Desktop]::AllowSetForegroundWindow($app.Id)
            } finally { [Lexift.Appearance.Desktop]::Release($fixture) }
        } finally { $guard.Dispose() }
        $script:stage = 'owned-window'
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do {
            if ($app.HasExited -or $timer.ElapsedMilliseconds -ge 15000) { throw 'no owned wizard' }
            [Threading.Thread]::Sleep(40)
            $wizard = [Lexift.Installation.Wizard]::Active($app.Id)
        } until ($wizard -ne [IntPtr]::Zero)
        $work = $screen.Work
        foreach ($move in 1,2) {
            [Lexift.Installation.Wizard]::Place($app.Id,$wizard,$work.Left,$work.Top,$work.Width,$work.Height)
            [Threading.Thread]::Sleep(165)
        }
        foreach ($page in 'welcome','components','directory') {
            $script:stage = "$page/identity"
            $timer.Restart()
            do {
                if ($app.HasExited -or $timer.ElapsedMilliseconds -ge 4500) { throw 'page timeout' }
                [Threading.Thread]::Sleep(60)
            } until ([Lexift.Installation.Wizard]::Ready($app.Id,$wizard,$page,$zh,$installRoot))
            [Threading.Thread]::Sleep(200)
            if (-not [Lexift.Installation.Wizard]::OnDisplay($app.Id,$wizard,$work.Left,$work.Top,$work.Right,$work.Bottom)) {
                throw 'outside work area'
            }
            $script:stage = "$page/frame"
            Save-WizardFrame $page
            if ($page -in 'welcome','components') {
                $script:stage = "$page/next"
                [Lexift.Installation.Wizard]::Next($app.Id,$wizard,$page,$zh)
            }
        }
        $script:stage = 'cancel'
        $closing = $true
        Close-Wizard
    } finally {
        if ($started -and -not $app.HasExited -and -not $closing -and $wizard -ne [IntPtr]::Zero) {
            try { Close-Wizard } catch { $script:retired = $false }
        }
        if ($started -and -not $app.HasExited) { $script:retired = $false }
        $app.Dispose()
    }
    $script:stage = 'unchanged'
    Assert-EmptyState
    Assert-OldState
}

$stage = 'preflight'
$failed = $false
$retired = $true
$awareness = $null
try {
    $package = Read-Package (Resolve-BuildFile $Setup) (Get-LexiftBuildVersion)
    $local = [Environment]::GetFolderPath('LocalApplicationData','DoNotVerify')
    $roaming = [Environment]::GetFolderPath('ApplicationData','DoNotVerify')
    $programs = [Environment]::GetFolderPath('Programs','DoNotVerify')
    $desktop = [Environment]::GetFolderPath('DesktopDirectory','DoNotVerify')
    foreach ($folder in $local,$roaming,$programs,$desktop) {
        if ($folder -match '\\AppData\\Local\\Packages(?:\\|$)' -or
            -not [Lexift.Installation.Native]::Inspect($folder,$true)) { throw 'redirected folder' }
    }
    if ($local -ine $env:LOCALAPPDATA -or $programs -ieq $desktop) { throw 'known folders' }
    $installRoot = Join-Path $local 'Programs\Lexift Next'
    $profileRoot = Join-Path $local 'LexiftNext'
    $programLink = Join-Path $programs 'Lexift Next.lnk'
    $desktopLink = Join-Path $desktop 'Lexift Next.lnk'
    Assert-EmptyState
    $oldState = Get-OldState
    $zh = $Language -eq 'zh'
    $awareness = [Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
    $displays = [Lexift.Appearance.Desktop]::Displays()
    $screens = if ($Dpi -eq 'Both') { @(96,120) } else { @([int]$Dpi) }
    Write-Record 'session.json' @{setup=$package.digest; locale=$Language; monitors=@($screens); no_install=$true}
    foreach ($value in $screens) {
        $screen = $displays | Where-Object Dpi -eq $value | Select-Object -First 1
        if ($null -eq $screen) { throw 'missing display' }
        Inspect-Wizard
        Write-Host "Passed $Language $value DPI and cancellation"
    }
} catch {
    $failed = $true
    $sites = @($_.ScriptStackTrace -split '\r?\n' | ForEach-Object {
        if ($_ -match '([a-zA-Z0-9_-]+\.ps1): line (\d+)') { "$($Matches[1])@$($Matches[2])" }
    })
    $reason=$_.Exception.GetBaseException().Message
    if($reason -cnotin 'missing heading or instructions','unrecognized sidebar pixels','welcome artwork overlaps text margin',
            'unexpected path editor','unknown illustrated dialog','page changed','clipped control','no owned wizard',
            'outside work area','redaction verification','unexpected cancellation','page timeout','invalid edit bounds',
            'control bounds','unavailable control','cancellation timeout','page identity'){$reason='unknown'}
    Write-Record 'result.json' @{
        reason=$reason; status='failed'; stage=$stage; error=$_.Exception.GetBaseException().GetType().Name
        sites=$sites; line=$_.InvocationInfo.ScriptLineNumber; retired=$retired
    }
} finally {
    if ($null -ne $awareness) { [Lexift.Appearance.Desktop]::RestoreCoordinates($awareness) }
}
if ($failed) { [Console]::Error.WriteLine("Wizard inspection failed at $stage"); exit 1 }
Write-Record 'result.json' @{status='passed'; retired=$retired; unchanged=$true; installed=$false}

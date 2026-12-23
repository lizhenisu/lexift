#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Windows.Automation

param([switch]$WithTrayProbe)

# Run the suites separately. Both require an unlocked two-DPI desktop.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Drawing.Common
if ($WithTrayProbe) { Add-Type -AssemblyName WindowsBase }
# TrayProbe uses the exact Desktop.Rect imported here. Compile them together
# only for an explicitly requested shell interaction.
$fixtureTypes = @(
    Join-Path $PSScriptRoot '../appearance/Desktop.cs'
    Join-Path $PSScriptRoot '../appearance/Pixels.cs'
    Join-Path $PSScriptRoot '../background/Entry.cs'
    if ($WithTrayProbe) { Join-Path $PSScriptRoot '../tray/TrayProbe.cs' }
)
Add-Type -Path $fixtureTypes
. (Join-Path $PSScriptRoot '../appearance/automation.ps1')
. (Join-Path $PSScriptRoot '../background/fixture.ps1')

function Start-PreferenceProcess {
    param(
        [ValidateSet('zh','en')][string]$Language='en',
        [ValidateSet('none','startup','startup-read','link')][string]$Fault='none',
        [switch]$Background
    )
    if ($null -ne $script:app) { throw 'previous process still owned' }
    if (-not [Lexift.Background.Source]::Free(1,32)) { throw 'Alt+Space was already registered' }
    Set-TestFocus
    $script:settingsTitle = if ($Language -eq 'zh') { 'Lexift Next · 设置' } else { 'Lexift Next · Settings' }
    $options = @("--$Language")
    $options += if ($Background) { '--background' } else { '--settings' }
    if ($Fault -ne 'none') { $options += "--test-fail-$Fault" }
    $script:startTimer = [Diagnostics.Stopwatch]::StartNew()
    $script:app = New-Launch $options
    # A test profile is the only mode allowed to touch these controls. Verify
    # the app's own test handshake and registration before any interaction.
    $marker = Join-Path $directory 'ready'
    do {
        if ($app.HasExited) { throw 'isolated process exited before ready' }
        if ([IO.File]::Exists($marker) -and [IO.File]::ReadAllText($marker) -ceq [string]$app.Id) { break }
        if ($startTimer.ElapsedMilliseconds -gt 5500) { throw 'profile handshake timed out' }
        [Threading.Thread]::Sleep(20)
    } while ($true)
    Wait-KeyState 32 $false
    Write-Record 'checks.jsonl' @{test='launch'; language=$Language; background=[bool]$Background; injection=$Fault; isolated=$true; free_before=$true}
    if (-not $Background) {
        $window = Wait-Window $settingsTitle
        Wait-Controls $window @('nav-general','nav-about','theme-light','theme-dark') | Out-Null
        return $window
    }
}

function Close-PreferenceProcess {
    param([IntPtr]$Window=[IntPtr]::Zero)
    if ($Window -ne [IntPtr]::Zero) {
        if (-not [Desktop]::Owned($app.Id,$Window)) { throw 'closing an unexpected window' }
        [Desktop]::Close($app.Id,$Window)
        Wait-Window $settingsTitle -Closed
    }
    # The shared fixture verifies our controlled foreground and registration
    # before Alt+Space and checks release after the in-app Quit command.
    Quit-FromPanel
}

function Set-PreferenceLayout {
    param([IntPtr]$Window, [int]$Dpi, [ValidateSet('light','dark')][string]$Theme)
    $display = $displays | Where-Object Dpi -eq $Dpi | Select-Object -First 1
    if ($Dpi -eq 96) { [Desktop]::Place($app.Id,$Window,$display,688,500) }
    else { [Desktop]::Place($app.Id,$Window,$display,930,650) }
    [Threading.Thread]::Sleep(160)
    $id = "theme-$Theme"
    $tree = Wait-Controls $Window @($id)
    if (-not $tree[$id].selected) { Invoke-Control $Window $id }
    Wait-Controls $Window @($id) @($id) | Out-Null
    Write-Record 'checks.jsonl' @{test='layout'; dpi=[Desktop]::GetDpiForWindow($Window); theme=$Theme; narrow=($Dpi -eq 96)}
}

function Invoke-PreferenceKey {
    param([IntPtr]$Window, [string]$Id, [int]$Key)
    for ($i=0; $i -lt 24; ++$i) {
        $tree = Wait-Controls $Window @($Id)
        if ($tree[$Id].enabled -and $tree[$Id].focused) {
            Send-Key $Window $Key
            return
        }
        Send-Key $Window 9
    }
    throw "Tab did not reach $Id"
}

function Wait-PreferenceMessage {
    param([IntPtr]$Window, [ValidateSet('startup','link')][string]$Kind, [string]$Stem)
    $message = if ($Kind -eq 'startup') { "Couldn’t change startup. Check permissions and try again." }
        else { "Couldn’t open the link. Check your default browser and retry." }
    $tree = Wait-Controls $Window @('app-feedback')
    if ($tree['app-feedback'].name -cne $message) { throw 'unexpected error feedback' }
    [Threading.Thread]::Sleep(260)
    Save-Client $Window $Stem | Out-Null
    Write-Record 'checks.jsonl' @{test='failure-message'; kind=$Kind; method='uia'; capture=$Stem}
}

function Invoke-PreferenceSuite {
    param([string]$Name,[string]$Binary,[scriptblock]$Scenario,[scriptblock]$Cleanup)
    $script:root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
    $original = [IO.Path]::GetFullPath($Binary,$root)
    if (-not [IO.File]::Exists($original)) { throw 'build the native-tests fixture first' }
    $run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
    $script:evidence = Join-Path $root "target/preferences/$run"
    New-Item -ItemType Directory -Path $evidence | Out-Null
    Write-Host "Evidence target/preferences/$run"
    $script:stage = 'initialization'
    $script:lastTree = @{}
    $script:app = $null
    $script:source = $null
    $script:uiaCache = New-Cache
    $script:executable = Join-Path $evidence '测试 Lexift Next.exe'
    $previous = [Desktop]::UsePhysicalCoordinates()
    $cursor = [Desktop]::Cursor()
    $copied = $false
    try {
        try {
            $script:displays = @([Desktop]::Displays() | Sort-Object Primary -Descending)
            if ($displays.Dpi -notcontains 96 -or $displays.Dpi -notcontains 120) { throw '100% and 125% displays required' }
            if (-not [Lexift.Background.Source]::Free(1,32)) { throw 'Alt+Space already registered' }
            $digest = (Get-FileHash -LiteralPath $original).Hash
            [IO.File]::Copy($original,$executable,$false)
            $copied = $true
            if ((Get-FileHash -LiteralPath $executable).Hash -ne $digest) { throw 'binary changed during copy' }
            Write-Record 'session.json' @{case=$Name; release_sha256=$digest; isolated=$true; unicode_and_spaces=$true}
            Set-TestProfile $Name
            if (Test-Path -LiteralPath $directory) { throw 'profile collision' }
            $script:source = [Lexift.Background.Source]::new()
            & $Scenario
            if ($null -ne $app) { throw 'fixture not shut down cleanly' }
        } catch {
            if ($null -ne $app -and $app.HasExited) {
                $panic = $app.FixtureError.Result
                $location = if ($panic -match '([a-z_0-9]+\.rs:\d+:\d+)') { $Matches[1] } else { 'unknown' }
                Write-Record 'exit.json' @{code=$app.ExitCode; panic_location=$location; borrowed=($panic -match 'borrow|lease|already being|already mutably')}
            }
            # An IME popup may still be active. Retain the stage and counts
            # only, without capturing the desktop or a pending composition.
            if ($Name -ceq 'compoundhandoff') { $script:lastTree = @{} }
            elseif ($null -ne $app -and -not $app.HasExited) {
                try {
                    $window = [Desktop]::GetForegroundWindow()
                    if ([Desktop]::Owned($app.Id,$window)) {
                        Save-Client $window 'failure' | Out-Null
                        $script:lastTree = Read-Controls $window
                    }
                } catch { Write-Host 'No unobscured app client for failure capture.' }
            }
            Write-Record 'failure.json' @{stage=$stage; line=$_.InvocationInfo.ScriptLineNumber; error=$_.Exception.GetBaseException().GetType().Name; controls=$lastTree}
            throw
        } finally {
            try {
                if ($null -ne $app) {
                    if (-not $app.HasExited) { $app.Kill(); if (-not $app.WaitForExit(3000)) { throw 'fixture did not exit' } }
                    $app.Dispose()
                    $script:app = $null
                }
                if ($null -ne $Cleanup) { & $Cleanup }
            } finally {
                try {
                    if ($null -ne $source) { $source.Dispose() }
                    if ($copied) {
                        for ($attempt=0; $attempt -lt 25; $attempt++) {
                            try { Remove-Item -LiteralPath $executable -ErrorAction Stop; break }
                            catch { if ($attempt -eq 24) { throw }; [Threading.Thread]::Sleep(100) }
                        }
                    }
                } finally {
                    [Desktop]::Move($cursor.X,$cursor.Y)
                    [Desktop]::RestoreCoordinates($previous)
                }
            }
        }
        Write-Record 'result.json' @{status='passed'; case=$Name; released=$true}
        Write-Output "Preference suite $Name passed."
    } catch {
        Write-Record 'result.json' @{status='failed'; case=$Name; stage=$stage; line=$_.InvocationInfo.ScriptLineNumber; error=$_.Exception.GetBaseException().GetType().Name}
        Write-Host "Failed at $stage"
        throw
    }
}

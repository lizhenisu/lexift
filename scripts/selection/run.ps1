#Requires -Version 7.4
using namespace Lexift.Appearance
[CmdletBinding()]
param([switch]$DebugBuild, [switch]$TransportOnly, [switch]$GuardOnly, [switch]$ManagedOnly)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$configuration = if ($DebugBuild) { 'debug' } else { 'release' }
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$binary = Join-Path $root "target/m5/selection-$configuration/selection-fixture.exe"
$run = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence = Join-Path $root "target/m5/selection-$run"
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence target/m5/selection-$run"
$sha = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash
$case = 'transport'
$source = $null
function Write-Result {
    param([string]$Status)
    $data = @{case=$case; result=$Status; build=$configuration; sha256=$sha}
    $json = ConvertTo-Json -InputObject $data -Compress
    [IO.File]::AppendAllText((Join-Path $evidence 'cases.jsonl'), $json + [Environment]::NewLine)
    Write-Host "$case $Status"
}
function Read-Reply {
    param([Diagnostics.Process]$Process)
    $line = $Process.StandardOutput.ReadLineAsync()
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while (-not $line.IsCompleted) {
        $source.Pump()
        if ($timer.ElapsedMilliseconds -gt 4000) { throw 'controlled helper timed out' }
        $source.Wait()
    }
    return $line.GetAwaiter().GetResult()
}
function Test-ManagedSelection {
    Add-Type -AssemblyName System.Windows.Forms
    $form = [System.Windows.Forms.Form]::new()
    try {
        $form.Text = 'Controlled managed editor'
        $form.ShowInTaskbar = $false
        $form.StartPosition = 'Manual'
        $form.SetBounds(110, 190, 530, 155)
        if ($case -eq 'guard-managed-button') {
            $control = [System.Windows.Forms.Button]::new()
            $control.Text = 'Test control'
        } else {
            $control = [System.Windows.Forms.TextBox]::new()
            $control.UseSystemPasswordChar = $case -eq 'guard-managed-secret'
            $control.HideSelection = $false
            $control.Text = 'AAcontrolled rangeBB'
        }
        $control.SetBounds(14, 18, 460, 28)
        $form.Controls.Add($control)
        $form.Show()
        $form.Activate()
        [void]$control.Focus()
        if ($control -is [System.Windows.Forms.TextBox]) {
            $length = if ($case -eq 'guard-managed-empty') { 0 } else { 16 }
            $control.Select(2, $length)
        }
        $source.Pump()
        if (-not $control.Focused -or [Desktop]::GetForegroundWindow() -ne $form.Handle -or
            -not [Lexift.SelectionTests.Source]::IsManagedFocus()) { throw 'managed fixture lost focus or class' }
        Test-Selection
    } finally { $form.Dispose() }
}
function Test-Selection {
    if ($case -notlike 'guard-managed*') { $source.Select($case) }
    $child = [Diagnostics.Process]::new()
    $start = $child.StartInfo
    $start.FileName = $binary
    $start.CreateNoWindow = $true
    $start.WindowStyle = 'Hidden'
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.ArgumentList.Add('--fixture')
    $start.ArgumentList.Add([string]$PID)
    $start.ArgumentList.Add($case)
    if ($case -in 'timeout','saturation') { $start.Environment['LEXIFT_FIXTURE_HANG'] = '1' }
    $running = $false
    try {
        $running = $child.Start()
        if (-not $running) { throw 'controlled fixture did not launch' }
        [void][Desktop]::AllowSetForegroundWindow($child.Id)
        if ((Read-Reply $child) -ne 'captured') { throw 'could not snapshot the controlled source' }
        $source.Change($case)
        $child.StandardInput.WriteLine('read')
        if ($case -eq 'hung') { [Threading.Thread]::Sleep(1100) }
        $reply = Read-Reply $child
        if ($reply -notmatch '^ok (match|empty|protected|stale|too-large|timed-out|bounded|audit-\d+-[01]) [0-9]+$') {
            if ($reply -match '^unexpected [A-Za-z]+( [0-9]+){1,3}( [A-Za-z]+( [01]){1,3})?$') { Write-Result $reply }
            throw 'unexpected result for synthetic selection'
        }
        if (-not $child.WaitForExit(1500) -or $child.ExitCode -ne 0) { throw 'helper shutdown failed' }
        Write-Result $reply
    } finally {
        if ($running -and -not $child.HasExited) { $child.Kill($true); [void]$child.WaitForExit(2500) }
        $child.Dispose()
    }
}
try {
    & $binary --transport | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'controlled worker handshake failed' }
    Write-Result 'authenticated'
    $case = 'unauthorized'
    $output = 'invalid-launch' | & $binary --selection-worker
    if ($LASTEXITCODE -ne 0 -or $null -ne $output) { throw 'external worker invocation was not silent' }
    Write-Result 'rejected'
    if ($TransportOnly) { return }
    Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Desktop.cs'), (Join-Path $PSScriptRoot 'Source.cs')
    $case = 'source'
    $launch = [Desktop]::PrepareLaunch()
    try { $source = [Lexift.SelectionTests.Source]::new() }
    finally { [Desktop]::Release($launch) }
    $cases = @()
    if (-not $GuardOnly) {
        $cases += 'plain','empty','password','whitespace','limit','over','stale','retired','hung','timeout','saturation','plain','panel'
    }
    $cases += 'guard-unapproved','guard-expired','guard-password','guard-retired','guard-empty','guard-changed','guard-unconfirmed','guard-approved'
    if ($ManagedOnly) { $cases = @() }
    foreach ($case in $cases) {
        Test-Selection
    }
    foreach ($case in 'guard-managed-secret','guard-managed-button','guard-managed-empty','guard-managed') {
        Test-ManagedSelection
    }
} catch {
    Write-Result 'failed'
    throw
} finally {
    if ($null -ne $source) { $source.Dispose() }
}

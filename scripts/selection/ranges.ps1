#Requires -Version 7.4
using namespace Lexift.Appearance
[CmdletBinding()]
param(
    [switch]$Check,
    [switch]$Desktop,
    [ValidatePattern('\A[0-9A-F]{64}\z')][string]$Sha256
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
if (!$IsWindows -or [IntPtr]::Size -ne 8 -or $Check -eq $Desktop -or ([bool]$Sha256 -ne [bool]$Desktop)) {
    throw 'choose -Check or -Desktop -Sha256 on Windows x64'
}
$inputFiles=@('Source.cs','RangeCase.cs','../appearance/Desktop.cs','../installation/Native.cs') |
    ForEach-Object { [IO.Path]::GetFullPath((Join-Path $PSScriptRoot $_)) }
Add-Type -Path $inputFiles
if ($Check) { return }
$binary=Join-Path $root 'target/m5/selection-release/selection-fixture.exe'
$identity=[Lexift.Installation.Native]::Inspect($binary,$false)
if (!$identity -or [Lexift.Installation.Native]::Hash($binary) -cne $Sha256) { throw 'unverified driver' }

function Read-RangeCase {
    param([string]$Kind,[string]$Mode,[int]$Scale)
    $tag=[Guid]::NewGuid().ToString('N')
    $record=[ordered]@{kind=$Kind;mode=$Mode;dpi=$Scale;stage='open';passed=$false}
    $case=$null
    $app=[Diagnostics.Process]::new()
    $started=$false
    try {
        $case=[Lexift.SelectionTests.Source+RangeCase]::new($hostWindow,$Scale,($Kind -ceq 'RICHEDIT50W'),$Mode,$tag)
        $record.stage='characters'
        $plan=$case.Plan()
        $start=$app.StartInfo
        $start.FileName=$binary
        $start.WorkingDirectory=$folder
        $start.WindowStyle='Hidden'
        $start.CreateNoWindow=$true
        $start.UseShellExecute=$false
        $start.RedirectStandardInput=$true
        $start.RedirectStandardOutput=$true
        $start.RedirectStandardError=$true
        [void]$start.Environment.Remove('LEXIFT_FIXTURE_HANG')
        $start.ArgumentList.Add('--ranges')
        $record.stage='launch'
        if ([Lexift.Installation.Native]::Inspect($binary,$false) -cne $identity -or
            ![Desktop]::Owned($PID,$hostWindow.Root) -or ![Desktop]::Owned($PID,$hostWindow.Edit)) { throw 'stale range test' }
        $started=$app.Start()
        if (!$started) { throw 'driver' }
        $record.stage='provider'
        $app.StandardInput.WriteLine("$PID $($hostWindow.Root.ToInt64()) $($hostWindow.Edit.ToInt64()) $tag $Scale $Kind $Mode $plan")
        $app.StandardInput.Close()
        $limit=[Diagnostics.Stopwatch]::StartNew()
        while (!$app.HasExited) {
            $hostWindow.Wait()
            if ($limit.Elapsed.TotalSeconds -gt 5) { throw 'driver timeout' }
        }
        $answer=$app.StandardOutput.ReadToEnd().TrimEnd()
        $errorText=$app.StandardError.ReadToEnd().TrimEnd()
        if ($app.ExitCode -or $errorText -or
            $answer -cnotmatch '\Averified (single|crlf|lf|cr|empty|protected) ([0-9]{1,2}) ([0-9]{1,9})\z') {
            if ($answer -cmatch '\Arejected ([A-Za-z]{1,32})\z') { $record.stage=$Matches[1] }
            elseif ($errorText -cmatch '\AError: (?:Custom \{ kind: Other, error: )?"([a-z]+)"(?: \})?\z') {
                $record.stage=$Matches[1]
            }
            throw 'unexpected range result'
        }
        $record.format=$Matches[1]
        $record.rectangles=[int]$Matches[2]
        $record.microseconds=[long]$Matches[3]
        $record.stage='receipt'
        $match=switch ($Mode) {
            'password' { $record.format -ceq 'protected' -and $record.rectangles -eq 0 }
            'empty' { $record.format -ceq 'empty' -and $record.rectangles -eq 0 }
            'single' { $record.format -ceq 'single' -and $record.rectangles -ge 1 }
            default { $record.format -cin 'cr','lf','crlf' -and $record.rectangles -ge 3 }
        }
        if (!$match -or $record.rectangles -gt 32 -or $record.microseconds -lt 1) { throw 'invalid receipt' }
        $record.stage='restore'
        $case.Verify()
        if ($case.Plan() -cne $plan) { throw 'editor moved' }
        $case.Dispose()
        $case=$null
        $record.stage='retired'
        $record.passed=$true
    } finally {
        try {
            if ($started -and !$app.HasExited) { $app.Kill($true); [void]$app.WaitForExit(3000) }
            $app.Dispose()
            if ($case) { $case.Dispose() }
        } finally {
            $line=$record | ConvertTo-Json -Compress
            [IO.File]::AppendAllText((Join-Path $folder 'results.jsonl'),$line+[Environment]::NewLine)
            Write-Host "$Scale $Kind $Mode $($record.stage)"
        }
    }
}

$stamp=[DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ')
$folder=Join-Path $root "target/m5/ranges-$stamp"
[void](New-Item -ItemType Directory -Path $folder)
Write-Host "ranges-$stamp"
$lease=[IO.File]::Open($binary,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
$previous=[IntPtr]::Zero
try {
    if ([Lexift.Installation.Native]::FileIdentity($lease.SafeFileHandle) -cne $identity -or
        [Lexift.Installation.Native]::Hash($binary) -cne $Sha256) { throw 'changed driver' }
    $manifest=[ordered]@{driver=$Sha256;files=@($inputFiles|ForEach-Object{[Lexift.Installation.Native]::Hash($_)})}
    [IO.File]::WriteAllText((Join-Path $folder 'inputs.json'),($manifest|ConvertTo-Json -Compress))
    $previous=[Desktop]::UsePhysicalCoordinates()
    $displays=[Desktop]::Displays()
    foreach ($scale in 96,120) {
        $screens=@($displays | Where-Object Dpi -eq $scale)
        if ($screens.Count -ne 1) { throw 'two distinct test displays required' }
        $launch=[Desktop]::PrepareLaunch()
        $hostWindow=$null
        try {
            try {
                $hostWindow=[Lexift.SelectionTests.Source]::new()
                [Desktop]::Place($PID,$hostWindow.Root,$screens[0],570,210)
            } finally { [Desktop]::Release($launch) }
            foreach ($kind in 'EDIT','RICHEDIT50W') {
                foreach ($mode in 'single','multi','reverse','readonly','empty','password') {
                    Read-RangeCase $kind $mode $scale
                }
            }
        } finally {
            if ($hostWindow) { $hostWindow.Dispose() }
        }
    }
    if ([Lexift.Installation.Native]::Hash($binary) -cne $Sha256) { throw 'driver replaced' }
    [IO.File]::WriteAllText((Join-Path $folder 'complete.json'),'{"cases":24,"displays":2}')
} finally {
    if ($previous -ne [IntPtr]::Zero) { [Desktop]::RestoreCoordinates($previous) }
    $lease.Dispose()
}

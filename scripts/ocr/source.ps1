#Requires -Version 7.4
# Dot-source only. No desktop operations until Start-OcrSource.

function Read-OcrSourceReply {
    param([Parameter(Mandatory)][Diagnostics.Process]$Child)
    $read=$Child.StandardOutput.ReadLineAsync()
    if (-not $read.Wait(4500)) {throw 'OCR source response timeout'}
    $line=$read.GetAwaiter().GetResult()
    if (-not $line -or $line.Length -gt 4096) {throw 'OCR source closed its control channel'}
    try {return ($line | ConvertFrom-Json -Depth 5 -ErrorAction Stop)}
    catch {throw 'invalid OCR source reply'}
}

function Stop-OcrSource {
    param([Parameter(Mandatory)]$Source)
    if ($Source.Closed) {return}
    $proc=$Source.Process
    try {
        if (-not $proc.HasExited) {
            try {$proc.StandardInput.WriteLine('quit'); $proc.StandardInput.Close()} catch {}
            if (-not $proc.WaitForExit(3500)) {
                $proc.Kill()
                [void]$proc.WaitForExit(3000)
                throw 'OCR fixture did not retire normally'
            }
        }
        if ($proc.ExitCode -ne 0) {throw 'OCR fixture exited unexpectedly'}
    } finally {
        $proc.Dispose()
        $Source.Closed=$true
    }
}

function Set-OcrSourceForeground {
    param([Parameter(Mandatory)]$Source, [ValidateSet(96,120)][int]$Dpi=120)
    if ($Source.Closed -or $Source.Process.HasExited) {throw 'OCR source no longer live'}
    $item=@($Source.Displays | Where-Object Dpi -eq $Dpi)
    if ($item.Count -ne 1) {throw 'OCR source display unavailable'}
    $target=[IntPtr]$item[0].Hwnd
    if (-not [Lexift.Appearance.Desktop]::Owned($Source.Pid,$target)) {throw 'stale OCR fixture window'}
    $current=[Lexift.Appearance.Desktop]::GetForegroundWindow()
    $launch=[IntPtr]::Zero
    $previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
    try {
        if (-not [Lexift.Appearance.Desktop]::Owned($Source.Pid,$current)) {
            # The launch helper clicks only its own checked, temporary HWND.
            $launch=[Lexift.Appearance.Desktop]::PrepareLaunch()
            if (-not [Lexift.Appearance.Desktop]::AllowSetForegroundWindow($Source.Pid)) {
                throw 'could not grant OCR fixture foreground'
            }
        }
        $Source.Process.StandardInput.WriteLine("activate $Dpi")
        $response=Read-OcrSourceReply $Source.Process
        if (-not $response.Ok -or [IntPtr]$response.Foreground -ne $target) {
            throw 'OCR fixture activation rejected'
        }
    } finally {
        if ($launch -ne [IntPtr]::Zero) {[Lexift.Appearance.Desktop]::Release($launch)}
        [Lexift.Appearance.Desktop]::RestoreCoordinates($previous)
    }
    if ([Lexift.Appearance.Desktop]::DwmFlush() -lt 0 -or [Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $target) {
        throw 'OCR source lost foreground before handoff'
    }
    $Source.Foreground=$target
    $Source.Current=$item[0]
}

function Start-OcrSource {
    param([ValidateSet(96,120)][int]$Dpi=120,[switch]$Selectable,
        [ValidatePattern('\A[0-9]{8}T[0-9]{6}\.[0-9]{7}Z\z')][string]$RecognitionStamp,
        [ValidatePattern('\A[A-F0-9]{64}\z')][string]$ExpectedHash)
    $binary=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../target/platform-check/release/examples/freeze.exe'))
    if ($RecognitionStamp -or $ExpectedHash) {
        if (!$RecognitionStamp -or !$ExpectedHash -or $Selectable) {throw 'private source mode'}
        $binary=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot "../../target/m9/recognition/$RecognitionStamp/freeze.exe"))
        if ([Lexift.Installation.Native]::Hash($binary) -cne $ExpectedHash) {throw 'changed source image'}
    }
    if (-not [IO.File]::Exists($binary)) {throw 'build scripts/ocr/freeze.ps1 first'}
    if (-not ('Lexift.Appearance.Desktop' -as [type])) {
        Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Desktop.cs')
    }
    $child=[Diagnostics.Process]::new()
    $start=$child.StartInfo
    $start.FileName=$binary
    $start.UseShellExecute=$false
    $start.CreateNoWindow=$true
    $start.WindowStyle='Hidden'
    $start.RedirectStandardInput=$true
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardError=$true
    $start.ArgumentList.Add($(if($Selectable){'--ocr-window-source'}else{'--ocr-source'}))
    if (-not $child.Start()) { $child.Dispose(); throw 'could not start OCR fixture' }
    $source=[pscustomobject]@{
        Process=$child
        Pid=$child.Id
        Closed=$false
        Displays=@()
        Current=$null
        Foreground=[IntPtr]::Zero
        Argument=''
        Text=''
    }
    try {
        $ready=Read-OcrSourceReply $child
        if (-not $ready.Ready -or $ready.Pid -ne $child.Id -or $ready.Text -cne 'Morning light' -or $ready.Displays.Count -ne 2) {
            throw 'invalid OCR source handshake'
        }
        if ($Selectable -and $ready.Selectable -ne $true) {throw 'ordinary test windows required'}
        $source.Displays=@($ready.Displays)
        $source.Text=$ready.Text
        $parts=@([string]$child.Id)
        foreach($screen in $source.Displays) {
            $line=$screen.TextRect
            if (-not [Lexift.Appearance.Desktop]::Owned($child.Id,[IntPtr]$screen.Hwnd) -or
                [Lexift.Appearance.Desktop]::GetDpiForWindow([IntPtr]$screen.Hwnd) -ne $screen.Dpi -or
                $screen.Dpi -notin 96,120 -or $screen.Color -cnotmatch '^#[A-F0-9]{6}$' -or
                $line.Width -le 0 -or $line.Height -le 0 -or $line.X -lt $screen.X -or $line.Y -lt $screen.Y -or
                $line.X+$line.Width -gt $screen.X+$screen.Width -or $line.Y+$line.Height -gt $screen.Y+$screen.Height) {
                throw 'invalid OCR source display'
            }
            $parts+=[string]$screen.Hwnd
        }
        $source.Argument=$parts -join ','
        Set-OcrSourceForeground $source -Dpi $Dpi
        return $source
    } catch {
        Stop-OcrSource $source
        throw
    }
}

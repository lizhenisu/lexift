#Requires -Version 7.4
# Dot-source only. Guarded synthetic surfaces share the M9 control protocol.
. (Join-Path $PSScriptRoot '../ocr/source.ps1')

function New-DesktopProbe {
    param([Parameter(Mandatory)][string]$Binary)
    $probe=[Diagnostics.Process]::new()
    $start=$probe.StartInfo
    $start.FileName=$Binary
    $start.UseShellExecute=$false
    $start.CreateNoWindow=$true
    $start.WindowStyle='Hidden'
    $start.RedirectStandardInput=$true
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardError=$true
    $start.Environment['LEXIFT_DESKTOP_FIXTURE']='1'
    [void]$start.Environment.Remove('LEXIFT_GEOMETRY_STALL_FIXTURE')
    [void]$start.Environment.Remove('LEXIFT_TEST_GEOMETRY_PID')
    return $probe
}

function Set-CaptureDocument {
    param([Parameter(Mandatory)]$Source,
        [Parameter(Mandatory)][ValidateSet('Vertical','Horizontal','Clear')][string]$Axis,
        [ValidateSet(96,120)][int]$Dpi=120,
        [ValidateRange(0,4096)][int]$Offset=240)
    if ($Source.Closed -or $Source.Process.HasExited) {throw 'document fixture no longer live'}
    $item=@($Source.Displays | Where-Object Dpi -eq $Dpi)
    if ($item.Count -ne 1) {throw 'document fixture display unavailable'}
    $previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
    try {
        $bounds=[Lexift.Appearance.Desktop]::Client($Source.Pid,[IntPtr]$item[0].Hwnd)
        if ($bounds.Width -lt 1050 -or $bounds.Height -lt 720) {throw 'display too small'}
        $code=switch($Axis) { 'Vertical' {10000+$Offset} 'Horizontal' {20000+$Offset} 'Clear' {0} }
        $Source.Process.StandardInput.WriteLine("document $Dpi $code")
        $result=Read-OcrSourceReply $Source.Process
        if (-not $result.Ok) {throw 'document fixture update failed'}
        return [pscustomobject]@{
            Left=($bounds.Left+600)
            Top=($bounds.Top+340)
            Right=($bounds.Left+1050)
            Bottom=($bounds.Top+720)
            Width=450
            Height=380
        }
    } finally {[Lexift.Appearance.Desktop]::RestoreCoordinates($previous)}
}

function Start-CaptureSource {
    param([ValidateSet(96,120)][int]$Dpi=120,[switch]$Hosted,
        [ValidatePattern('^\d{8}T\d{6}\.\d{7}Z$')][string]$TrayStamp)
    $binary=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../target/platform-check/release/examples/desktop_probe.exe'))
    if (-not [IO.File]::Exists($binary)) {throw 'build scripts/desktop-capture/run.ps1 first'}
    if (-not ('Lexift.Appearance.Desktop' -as [type])) {
        Add-Type -Path (Join-Path $PSScriptRoot '../appearance/Desktop.cs')
    }
    if ($TrayStamp) {
        # Cargo can hard-link its build outputs. The mixed-pin tray test
        # must reauthenticate a single-link image while its child is live.
        if ($Hosted -or ![Lexift.Installation.Native]::Inspect([IO.Path]::GetDirectoryName($binary),$true) -or
            ([IO.File]::GetAttributes($binary) -band [IO.FileAttributes]::ReparsePoint)) {throw 'unexpected desktop probe'}
        $folder=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot "../../target/m12/live-ui/$TrayStamp"))
        $folderKey=[Lexift.Installation.Native]::Inspect($folder,$true)
        if (!$folderKey) {throw 'unknown tray proof folder'}
        $copy=Join-Path $folder ('desktop-probe-'+[guid]::NewGuid().ToString('N')+'.exe')
        $hash=(Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash
        [IO.File]::Copy($binary,$copy,$false)
        if ([Lexift.Installation.Native]::Inspect($folder,$true) -cne $folderKey -or
            [Lexift.Installation.Native]::Hash($copy) -cne $hash -or
            (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash -cne $hash) {throw 'changed desktop probe'}
        $binary=$copy
    }
    $child=New-DesktopProbe -Binary $binary
    if ($Hosted){$child.StartInfo.ArgumentList.Add('--surface-hosted')}
    else {$child.StartInfo.ArgumentList.Add('--surface')}
    if (-not $child.Start()) {$child.Dispose(); throw 'could not start desktop source'}
    $source=[pscustomobject]@{
        TrayImage=if ($TrayStamp) {$binary} else {$null}
        TrayHash=if ($TrayStamp) {$hash} else {$null}
        Process=$child
        Pid=$child.Id
        Closed=$false
        Displays=@()
        Current=$null
        Foreground=[IntPtr]::Zero
        Argument=''
    }
    try {
        $ready=Read-OcrSourceReply $child
        if (-not $ready.Ready -or $ready.Pid -ne $child.Id -or $ready.Displays.Count -ne 2) {
            throw 'invalid desktop source handshake'
        }
        $source.Displays=@($ready.Displays)
        $parts=@([string]$child.Id)
        foreach($screen in $source.Displays) {
            if (-not [Lexift.Appearance.Desktop]::Owned($child.Id,[IntPtr]$screen.Hwnd) -or
                [Lexift.Appearance.Desktop]::GetDpiForWindow([IntPtr]$screen.Hwnd) -ne $screen.Dpi -or
                $screen.Dpi -notin 96,120) {
                throw 'invalid desktop source display'
            }
            $parts+=[string]$screen.Hwnd
        }
        if ($source.Displays[0].Dpi -eq $source.Displays[1].Dpi) {throw 'missing fixture monitor'}
        $source.Argument=$parts -join ','
        Set-OcrSourceForeground $source -Dpi $Dpi
        return $source
    } catch {
        Stop-OcrSource $source
        throw
    }
}

#Requires -Version 7.4
[CmdletBinding()]
param(
    [string]$Binary='target/m10/lexift-next-native.exe',
    [ValidateSet('en','zh')][string[]]$Languages=@('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [switch]$Check
)

Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../context/preview.ps1')
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')
. (Join-Path $PSScriptRoot 'storage.ps1')
. (Join-Path $PSScriptRoot 'controls.ps1')
. (Join-Path $PSScriptRoot 'scenario.ps1')

$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
if ($Check) {
    $sample=Convert-CaptureConfig @'
version = 1
mode = "polygon"
prefix = "文档 2.0"
pin_copy = true
auto_save = false
directory = 'C:\Synthetic\导出目录'
'@
    if ($sample.version -cne '1' -or $sample.mode -cne 'polygon' -or $sample.prefix -cne '文档 2.0' -or
        $sample.pin_copy -cne 'true' -or $sample.auto_save -cne 'false' -or
        $sample.directory -cne 'C:\Synthetic\导出目录') { throw 'fixture reader failed' }
    $bad=@('version=2',('version=1'+[Environment]::NewLine+'version=1'),'[config]','unknown=0')
    foreach ($text in $bad) {
        $rejected=$false
        try { Convert-CaptureConfig $text | Out-Null } catch { $rejected=$true }
        if (-not $rejected) { throw 'malformed input accepted' }
    }
    Write-Output 'Capture settings fixture passed offline checks'
    return
}

$source=$null
$app=$null
$observed=@()
$previous=$null
$cursor=$null
$evidence=$null
$stage='preflight'
$profiles=0
try {
    $executable=[IO.Path]::GetFullPath($Binary,$root)
    $target=[IO.Path]::GetFullPath((Join-Path $root 'target'))
    if (-not $executable.StartsWith($target+'\',[StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetExtension($executable) -ine '.exe') { throw 'native-tests executable required' }
    $hash=[Lexift.Installation.Native]::Hash($executable)
    $stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
    $folder=Join-Path $root "target/m10/capture-settings/$stamp"
    if ([Lexift.Installation.Native]::Inspect($folder,$true)) { throw 'evidence collision' }
    New-Item -ItemType Directory -Path $folder | Out-Null
    if (-not [Lexift.Installation.Native]::Inspect($folder,$true)) { throw 'new evidence directory missing' }
    $evidence=$folder
    Write-Host "Evidence target/m10/capture-settings/$stamp"
    Write-Record 'session.json' @{release_sha256=$hash; locales=$Languages; dpi=$Dpi; isolated=$true; directory_picker='fixture'}
    $uiaCache=New-Cache
    $previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    foreach ($requestedDpi in $Dpi) {
        if ($displays.Dpi -notcontains $requestedDpi) { throw 'display unavailable' }
    }
    if (-not [Lexift.Background.Source]::Free(1,32)) { throw 'Alt+Space unavailable' }
    $source=[Lexift.Background.Source]::new()
    foreach ($locale in $Languages) {
        foreach ($requestedDpi in $Dpi) {
            $stage='profile-identity'
            Set-TestProfile "c$locale$requestedDpi"
            if ([Lexift.Installation.Native]::Inspect($directory,$true)) { throw 'profile already exists' }
            New-Item -ItemType Directory -Path $directory | Out-Null
            $profileKey=[Lexift.Installation.Native]::Inspect($directory,$true)
            if (-not $profileKey) { throw 'profile identity' }
            $captureFile=Join-Path $directory 'capture.toml'
            $exports=Join-Path $directory 'exports'
            $pickerKey=$null
            $directoryChosen=$false
            New-Item -ItemType Directory -Path $exports | Out-Null
            $exportKey=[Lexift.Installation.Native]::Inspect($exports,$true)
            Assert-CaptureProfile
            $marker=[IO.File]::Open((Join-Path $directory 'context'),'CreateNew','Write','None')
            try { $marker.Write([Text.Encoding]::ASCII.GetBytes('empty'),0,5) } finally { $marker.Dispose() }
            Start-CaptureSettings
            Test-CaptureFirstUse
            Test-CaptureWriteFaults
            Test-CaptureSelection
            Test-CaptureScrolling
            Test-CaptureFolderAndRestart
            if ($null -ne $app) { throw 'process still active' }
            ++$profiles
            Write-Host "Passed $locale $requestedDpi DPI"
        }
    }
    Write-Record 'result.json' @{status='passed'; profiles=$profiles; native_folder_dialog=$false; output_tested=$false}
} catch {
    if ($null -ne $evidence) {
        $sites=@($_.ScriptStackTrace -split '\r?\n' | ForEach-Object {
            if ($_ -match '([a-zA-Z0-9_-]+\.ps1): line (\d+)') { "$($Matches[1])@$($Matches[2])" }
        })
        Write-Record 'result.json' @{
            status='failed'; stage=$stage; controls=$observed; sites=$sites; line=$_.InvocationInfo.ScriptLineNumber
            error=$_.Exception.GetBaseException().GetType().Name
        }
    }
    throw "Capture settings test failed at $stage"
} finally {
    if ($null -ne $app) {
        if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(3000) }
        $app.Dispose()
    }
    if ($null -ne $source) { $source.Dispose() }
    if ($null -ne $cursor) { [Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y) }
    if ($null -ne $previous) { [Lexift.Appearance.Desktop]::RestoreCoordinates($previous) }
}

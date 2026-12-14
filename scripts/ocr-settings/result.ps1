#Requires -Version 7.4
[CmdletBinding()]
param(
    [string]$Binary='target/m9/lexift-next-native.exe',
    [ValidateSet('en','zh')][string[]]$Languages=@('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [ValidateSet('ready','long','failed','busy')][string[]]$Cases=@('ready','long','failed','busy'),
    [switch]$Check
)

Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot 'integrity.ps1')
. (Join-Path $PSScriptRoot 'result-controls.ps1')
. (Join-Path $PSScriptRoot 'result-cases.ps1')
Add-Type -Path (Join-Path $PSScriptRoot 'Navigation.cs')

$sample=@('Morning light','早上好，你好世界。','아침 햇살') -join [char]10
if (-not $sample.EndsWith('햇살') -or $sample.Substring(0,17) -cne ('Morning light'+[char]10+'早上好')) {
    throw 'invalid fixture'
}
if ($Check) { Write-Host 'Result fixture and PowerShell helpers verified offline'; return }

$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable=[IO.Path]::GetFullPath($Binary,$root)
Assert-OcrPath $executable (Join-Path $root 'target')
if ([IO.Path]::GetExtension($executable) -ine '.exe') { throw 'native-tests executable required' }
$hash=(Get-FileHash -LiteralPath $executable).Hash
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $root "target/m9/ocr-result/$stamp"
New-Item -ItemType Directory -Path $evidence | Out-Null
Assert-OcrPath $evidence (Join-Path $root 'target/m9') -Directory
Write-Host "Evidence target/m9/ocr-result/$stamp"
Write-Record 'session.json' @{
    release_sha256=$hash; locales=$Languages; dpi=$Dpi; cases=$Cases
    isolated=$true; source='controlled UI text'; copy='profile digest'; system_clipboard=$false
}
$stage='preflight'
$observed=@()
$source=$null
$app=$null
$cursor=$null
$profiles=0
$uiaCache=New-Cache
$previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
try {
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    if (-not [Lexift.Background.Source]::Free(1,32)) { throw 'Alt+Space unavailable' }
    $source=[Lexift.Background.Source]::new()
    foreach ($locale in $Languages) {
        $translationTitle=if ($locale -eq 'zh') {'Lexift Next · 翻译'} else {'Lexift Next · Translation'}
        foreach ($requestedDpi in $Dpi) {
            $origin=$displays | Where-Object Dpi -eq $requestedDpi | Select-Object -First 1
            if ($null -eq $origin) { throw 'display unavailable' }
            foreach ($scene in $Cases) {
                $tag="$locale-$requestedDpi-$scene"
                Start-ResultCase
                switch ($scene) {
                    'ready' { Test-ReadyResult }
                    'long' { Test-LongResult }
                    'failed' { Test-FailedResult }
                    'busy' { Test-BusyResult }
                }
                $stage="$tag/exit"
                Wait-Window $resultTitle -Closed
                if ($app.HasExited) { throw 'closing result stopped background service' }
                Quit-FromPanel
                if ($null -ne $app) { throw 'process still active' }
                $profiles++
                Write-Host "Passed $tag"
            }
        }
    }
    Write-Record 'result.json' @{status='passed'; profiles=$profiles; clipboard='isolated'; recognizer_tested=$false}
} catch {
    $sites=@($_.ScriptStackTrace -split '\r?\n' | ForEach-Object {
        if ($_ -match '([a-zA-Z0-9_-]+\.ps1): line (\d+)') { "$($Matches[1])@$($Matches[2])" }
    })
    Write-Record 'result.json' @{
        status='failed'; stage=$stage; controls=$observed; sites=$sites; line=$_.InvocationInfo.ScriptLineNumber
        error=$_.Exception.GetBaseException().GetType().Name
    }
    throw "OCR result test failed at $stage"
} finally {
    if ($null -ne $app) {
        if (-not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(3000) }
        $app.Dispose()
    }
    if ($null -ne $source) { $source.Dispose() }
    if ($null -ne $cursor) { [Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y) }
    [Lexift.Appearance.Desktop]::RestoreCoordinates($previous)
}

#Requires -Version 7.4
[CmdletBinding(DefaultParameterSetName='Scenarios')]
param(
    [string]$Binary='target/m9/lexift-next-native.exe',
    [ValidateSet('en','zh')][string[]]$Languages=@('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [Parameter(ParameterSetName='Palette',Mandatory)][switch]$PaletteGrid,
    [Parameter(ParameterSetName='Scenarios')]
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
if ($PaletteGrid) {
    . (Join-Path $PSScriptRoot '../appearance/matrix.ps1')
    $Cases=@('ready')
    $themes=@('light','dark','system')
    $variants=@(foreach ($theme in $themes) {
        foreach ($accent in $accents) {
            @{scene='ready'; name="ready-$theme-$accent"; theme=$theme; accent=$accent}
        }
    })
    if ($variants.Count -ne 18 -or ($variants.name|Sort-Object -Unique).Count -ne 18) {
        throw 'incomplete theme coverage'
    }
} else {
    $variants=@(foreach ($name in $Cases) {
        @{scene=$name; name=$name; theme='paired'; accent='lavender'}
    })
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
$session=@{
    release_sha256=$hash; locales=$Languages; dpi=$Dpi; cases=$Cases
    isolated=$true; source='controlled UI text'; copy='profile digest'; system_clipboard=$false
}
if ($PaletteGrid) {
    $preference=Get-SystemChoice
    if ($preference -notin 'light','dark') {throw 'system appearance unavailable'}
    $session.palette=@{themes=$themes; accents=$accents; system=$preference}
}
Write-Record 'session.json' $session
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
            foreach ($variant in $variants) {
                $scene=$variant.scene
                $tag="$locale-$requestedDpi-$($variant.name)"
                if ($PaletteGrid -and (Get-SystemChoice) -cne $preference) {throw 'system appearance changed'}
                Start-ResultCase -Theme $variant.theme -Accent $variant.accent
                switch ($scene) {
                    'ready' { if ($PaletteGrid) {Test-PaletteResult} else {Test-ReadyResult} }
                    'long' { Test-LongResult }
                    'failed' { Test-FailedResult }
                    'busy' { Test-BusyResult }
                }
                $stage="$tag/exit"
                Wait-Window $resultTitle -Closed
                if ($app.HasExited) { throw 'closing result stopped background service' }
                Quit-FromPanel
                if ($null -ne $app) { throw 'process still active' }
                if ($PaletteGrid) {
                    if ((Get-SystemChoice) -cne $preference) {throw 'system appearance changed'}
                    Write-Record 'checks.jsonl' @{case=$tag;test='retired';hotkey_free=$true}
                }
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

#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Drawing
using namespace System.Windows.Automation
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][string]$Archives,
    [ValidateSet('zh','en')][string]$Language='zh',
    [ValidateSet('All','Basic','Ink','Seam','Shapes','Text')][string]$Suite='All',
    [switch]$Check
)
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../ocr/source.ps1')
. (Join-Path $PSScriptRoot '../ocr-settings/integrity.ps1')
. (Join-Path $PSScriptRoot '../recognition/session.ps1')
. (Join-Path $PSScriptRoot 'client.ps1')
. (Join-Path $PSScriptRoot 'cases.ps1')
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable=[IO.Path]::GetFullPath($Binary,$root)
Assert-OcrPath $executable (Join-Path $root 'target')
$sha=(Get-FileHash -LiteralPath $executable).Hash
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $root "target/m10/screen/$stamp"
New-Item -ItemType Directory -Path $evidence|Out-Null
Write-Host "Evidence target/m10/screen/$stamp"
$stage='input'
$leases=[Collections.Generic.List[IO.Stream]]::new()
$catalogs=@{}
$desktopSource=$app=$source=$previous=$cursor=$null
$lastTree=@{}
$settingsTitle=if ($Language -eq 'zh') {'Lexift Next · 设置'}else{'Lexift Next · Settings'}
$overlayTitle=if ($Language -eq 'zh') {'Lexift Next · 截图'}else{'Lexift Next · Screenshot'}
$resultsTitle=if ($Language -eq 'zh') {'Lexift Next · 识别结果'}else{'Lexift Next · Recognized text'}
$checks=0
try {
    Open-OcrArchives
    if ($Check) {Write-Host 'Verified archives and scripts';return}
    $previous=[Desktop]::UsePhysicalCoordinates()
    $cursor=[Desktop]::Cursor()
    $displays=@([Desktop]::Displays())
    if ($displays.Count -ne 2 -or 96 -notin $displays.Dpi -or 120 -notin $displays.Dpi){throw 'dual display expected'}
    foreach ($key in 32,83,84,88) {if (-not [Lexift.Background.Source]::Free(1,$key)) {throw 'required shortcut already occupied'}}
    $source=[Lexift.Background.Source]::new()
    $uiaCache=New-Cache
    Set-TestProfile "o${Language}96"
    if (Test-Path -LiteralPath $directory) {throw 'profile collision'}
    New-Item -ItemType Directory -Path $directory|Out-Null
    $profileKey=[Lexift.Installation.Native]::Inspect($directory,$true)
    $ocrRoot=Join-Path $directory 'ocr'
    $exports=Join-Path $directory 'exports'
    New-Item -ItemType Directory -Path $exports|Out-Null
    Assert-OcrPath $exports $directory -Directory
    Install-RecognitionInput
    $tag=if($Language -eq 'en'){'en'}else{'zh-CN'}
    $mode=if($Language -eq 'en'){'dark'}else{'light'}
    [IO.File]::WriteAllText($configuration,@"
version = 1
language = "$tag"
theme = "$mode"
accent = "lavender"
hotkey = "Alt+Space"
first_tip_shown = true
show_recent = true
recent_limit = 5
"@)
    [IO.File]::WriteAllText((Join-Path $directory 'capture.toml'),@"
version = 1
ask_mode = false
directory = '$exports'
prefix = 'Frame'
"@)
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    $stage='source'
    $desktopSource=Start-OcrSource -Dpi 120
    $stage='launch'
    $app=New-Launch @("--$Language",'--background','--test-ocr-source',$desktopSource.Argument)
    $ready=Join-Path $directory 'ready'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 7200) {throw 'isolated launch failed'}
        [Threading.Thread]::Sleep(20)
    } until ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    Wait-KeyState 83 $false
    Write-Record 'setup.json' @{sha=$sha; locale=$Language; clipboard='isolated'; source='generated HWND'; suite=$Suite}
    foreach($dpi in 120,96){
        foreach ($case in 'Basic','Seam','Ink','Shapes','Text'){
            if ($Suite -ne 'All' -and $Suite -ne $case){ continue }
            switch ($case){
                Basic {Test-Rectangle $dpi}
                Ink {Test-Ink $dpi}
                Seam {Test-Seam $dpi}
                Shapes {Test-Shape $dpi}
                Text {Test-Text $dpi}
            }
            Write-Host "Passed $Language $dpi DPI $case"
        }
    }
    $stage='exit'
    Stop-OcrSource $desktopSource
    $desktopSource=$null
    Quit-FromPanel
    Wait-KeyState 83 $true
    Write-Record 'result.json' @{status='passed'; outputs=$checks; dpi=@(120,96); suite=$Suite}
} catch {
    $row=@{stage=$stage; status='failed'; code=$_.Exception.GetBaseException().GetType().Name;
        controls=@($lastTree.Keys|Where-Object {$_ -match '^(anno|capture|ocr)-[a-z0-9-]+$'}|Sort-Object);
        sites=@($_.ScriptStackTrace -split "`n"|ForEach-Object{if($_ -match '([a-zA-Z0-9_-]+\.ps1): line (\d+)'){"$($Matches[1])@$($Matches[2])"}})}
    if ($null -ne $app -and $app.HasExited) {
        $row.exit=$app.ExitCode
        if ($app.FixtureError.Result -match '([a-z_0-9]+\.rs:\d+:\d+)'){$row.panic=$Matches[1]}
    }
    Write-Record 'result.json' $row
    throw "Screen test failed at $stage ($($row.sites))"
} finally {
    try {
        if ($null -ne $app){
            if (-not $app.HasExited){$app.Kill();[void]$app.WaitForExit(5000)}
            $app.Dispose()
        }
        if ($null -ne $desktopSource) { Stop-OcrSource $desktopSource }
    } finally {
        if ($null -ne $source) {$source.Dispose()}
        foreach ($lease in $leases){$lease.Dispose()}
        if ($null -ne $cursor) {[Desktop]::Move($cursor.X,$cursor.Y)}
        if ($null -ne $previous) {[Desktop]::RestoreCoordinates($previous)}
    }
}

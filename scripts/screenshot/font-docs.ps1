#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$Sha256,
    [ValidateSet('zh','en')][string]$Language='en',
    [ValidateSet(96,120)][int]$Dpi=120,
    [switch]$BusyBindings,
    [switch]$BusyAnnotation,
    [switch]$Untouched
)

. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../ocr/source.ps1')
. (Join-Path $PSScriptRoot '../ocr-settings/integrity.ps1')
. (Join-Path $PSScriptRoot '../recognition/session.ps1')
. (Join-Path $PSScriptRoot 'client.ps1')
. (Join-Path $PSScriptRoot 'tools.ps1')
. (Join-Path $PSScriptRoot 'effects.ps1')
. (Join-Path $PSScriptRoot 'paths.ps1')
. (Join-Path $PSScriptRoot 'glyphs.ps1')
# Reuse only the process- and HWND-guarded Lower() method. No OCR or model.
$Check=$false
$Case='history-ocr'
. (Join-Path $PSScriptRoot '../capture-style/history-ocr.ps1')
. (Join-Path $PSScriptRoot 'font-docs-cases.ps1')

$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable=[IO.Path]::GetFullPath($Binary,$root)
Assert-OcrPath $executable (Join-Path $root 'target')
$digest=$Sha256.ToUpperInvariant()
if ([IO.Path]::GetExtension($executable) -ine '.exe' -or [Native]::Hash($executable) -cne $digest) {throw 'wrong native host'}
Assert-FontBuild
$Language=$Language.ToLowerInvariant()
$initialLanguage=$Language
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $root "target/m11/font-docs/$stamp"
New-Item -ItemType Directory -Path $evidence -ErrorAction Stop | Out-Null
Assert-OcrPath $evidence (Join-Path $root 'target/m11/font-docs') -Directory
Write-Host "Evidence target/m11/font-docs/$stamp"
$stage='init'
$app=$source=$desktopSource=$cursor=$previous=$null
$lastTree=@{}
$bindings=New-TestBindings -BusyBindings:$BusyBindings -BusyAnnotation:$BusyAnnotation
Set-FontLocale $Language
try {
    $previous=[Desktop]::UsePhysicalCoordinates()
    $cursor=[Desktop]::Cursor()
    $displays=@([Desktop]::Displays())
    if ($displays.Count -ne 2 -or 96 -notin $displays.Dpi -or 120 -notin $displays.Dpi) {
        $stage='missing-layout'
        throw 'two-DPI layout required'
    }
    Assert-TestBindings $bindings
    $source=[Lexift.Background.Source]::new()
    $uiaCache=New-Cache
    Set-TestProfile ('o'+$Language+'96')
    if (Test-Path -LiteralPath $directory) {throw 'profile collision'}
    New-Item -ItemType Directory -Path $directory | Out-Null
    $profileKey=[Native]::Inspect($directory,$true)
    $ocrRoot=Join-Path $directory 'ocr'
    Assert-OcrProfile
    $tag=if ($Language -eq 'zh') {'zh-CN'} else {'en'}
    $theme=if ($Language -eq 'zh') {'light'} else {'dark'}
    [IO.File]::WriteAllText($configuration,@"
version = 1
language = "$tag"
theme = "$theme"
accent = "lavender"
hotkey = "Alt+Space"
annotation_hotkey = "$($bindings.chord)"
first_tip_shown = true
show_recent = true
recent_limit = 5
"@)
    [IO.File]::WriteAllText((Join-Path $directory 'capture.toml'),@"
version = 1
ask_mode = false
mode = "rectangle"
pin_copy = false
"@)
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    $stage='cards'
    $desktopSource=Start-OcrSource -Dpi $Dpi
    $card=$desktopSource.Current
    $line=$card.TextRect
    # Like the earlier desktop tool, fixed watermarks are anchored to
    # the monitor. Use a flat bottom-centre crop that contains its anchor.
    $cropX=[int][math]::Floor(($card.Width-605)/2)
    $cropY=$card.Height-337
    if ($card.Width -lt 800 -or $card.Height -lt 640 -or
        ($line.X -lt $card.X+$cropX+605 -and $line.X+$line.Width -gt $card.X+$cropX -and
        $line.Y -lt $card.Y+$cropY+335 -and $line.Y+$line.Height -gt $card.Y+$cropY)) {
        $stage='missing-flat-card'
        throw 'the flat test region intersects the fixture text'
    }
    $stage='host'
    $app=New-Launch @("--$Language",'--background','--test-ocr-source',$desktopSource.Argument)
    $ready=Join-Path $directory 'ready'
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 7500) {throw 'isolated host failed to start'}
        [Threading.Thread]::Sleep(25)
    } until ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    foreach ($key in $bindings.required) {Wait-KeyState $key $false}
    Assert-ExternalBindings $bindings
    Assert-FontSource
    Write-Record 'setup.json' @{sha=$digest;language=$Language;dpi=$Dpi;untouched=[bool]$Untouched;
        theme=$theme;crop=@($card.Width,$card.Height,$cropX,$cropY);external=$bindings.external;required=$bindings.required;source='owned-cards';clipboard='isolated';color=$card.Color}
    Test-FontDefaults
    if (-not $Untouched) {
        $otherLanguage=if ($Language -eq 'zh') {'en'} else {'zh'}
        Switch-FontLanguage $otherLanguage
        Test-FontDefaults
        New-FontDocument 'base' @('Arial','Segoe UI','Times New Roman') @('text','number','watermark')
        Switch-FontLanguage $initialLanguage
        New-FontDocument 'reopen' @('Arial','Segoe UI','Times New Roman') @()
        New-FontDocument 'text' @('Times New Roman','Segoe UI','Times New Roman') @('text')
        Test-FontHistory
        New-FontDocument 'number' @('Times New Roman','Arial','Times New Roman') @('number')
        New-FontDocument 'mark' @('Times New Roman','Arial','Segoe UI') @('watermark')
        New-FontDocument 'reset' @('Arial','Segoe UI','Times New Roman') @('text','number','watermark')
        New-FontDocument 'alias-zh' @('微软雅黑','Segoe UI','Times New Roman') @('text')
        New-FontDocument 'alias-en' @('Microsoft YaHei','Segoe UI','Times New Roman') @('text')
    }
    $stage='exit'
    Stop-OcrSource $desktopSource
    $desktopSource=$null
    Quit-FromPanel
    foreach ($key in $bindings.required) {Wait-KeyState $key $true}
    Assert-ExternalBindings $bindings
    Assert-OcrProfile
    if ([Native]::Hash($executable) -cne $digest) {throw 'host changed'}
    $stage='replay'
    $python=(Get-Command python -CommandType Application | Select-Object -First 1).Source
    $result=& $python -I -B (Join-Path $PSScriptRoot 'font_docs.py') --measure $stamp $digest
    if ($LASTEXITCODE -ne 0) {throw 'independent font validation failed'}
    Write-Record 'verified.json' ($result | ConvertFrom-Json -Depth 6)
    Write-Record 'result.json' @{status='passed';language=$initialLanguage;dpi=$Dpi;untouched=[bool]$Untouched}
} catch {
    $status=if ($stage -in 'missing-layout','missing-flat-card','missing-family') {'not-covered'} else {'failed'}
    $stack=@($_.ScriptStackTrace -split '\r?\n' | ForEach-Object {
        if ($_ -match '([A-Za-z0-9-]+\.ps1):\D+(\d+)\s*\z') {$Matches[1]+'@'+$Matches[2]}
    } | Select-Object -First 6)
    $entry=$_.InvocationInfo
    $site=if ($entry.ScriptName) {[IO.Path]::GetFileName($entry.ScriptName)+'@'+$entry.ScriptLineNumber}
    Write-Record 'result.json' @{stage=$stage;status=$status;code=$_.Exception.GetBaseException().GetType().Name;site=$site;stack=$stack}
    if ($app -and !$app.HasExited -and $desktopSource -and $stage -match '^(base|reopen|text|number|mark|reset|alias-zh|alias-en)-') {
        try {
            Assert-FontSource
            $window=[Desktop]::GetForegroundWindow()
            $active=[Desktop]::FindExcept($app.Id,$overlayTitle,[IntPtr]::Zero)
            if ($active -ne $window) {$active=[Desktop]::FindExcept($app.Id,$overlayTitle,$active)}
            if ($active -eq $window -and [Desktop]::Owned($app.Id,$window) -and [Desktop]::GetDpiForWindow($window) -eq $Dpi) {
                [void](Save-Client $window 'failure')
            }
        } catch {}
    }
    throw "Font document check $status at $stage"
} finally {
    try {
        if ($null -ne $app) {
            if (-not $app.HasExited) {$app.Kill();[void]$app.WaitForExit(4000)}
            $app.Dispose()
        }
        if ($null -ne $desktopSource) {Stop-OcrSource $desktopSource}
    } finally {
        if ($null -ne $source) {$source.Dispose()}
        if ($null -ne $cursor) {[Desktop]::Move($cursor.X,$cursor.Y)}
        if ($null -ne $previous) {[Desktop]::RestoreCoordinates($previous)}
    }
}

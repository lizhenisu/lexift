#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$Sha256,
    [ValidateSet('settings','imageeditor','imagepin')][string[]]$Roles=@('settings','imageeditor','imagepin'),
    [ValidateSet(96,120)][int[]]$Dpi=@(120,96),
    [switch]$Check
)

. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot 'product.ps1')
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')

function Check-Document([IntPtr]$Window,[switch]$Rotated) {
    $size=if($Rotated){'240 × 400 px'}else{'400 × 240 px'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $Window @('picture-dimensions','picture-stage','picture-undo')
        if ($tree['picture-dimensions'].name -ceq $size -and
            $tree['picture-undo'].enabled -eq $Rotated.IsPresent) { return }
        [Threading.Thread]::Sleep(23)
    } while ($clock.ElapsedMilliseconds -lt 3000)
    throw 'image state lost'
}

function Invoke-RoleTrial([string]$Role,[int]$Initial) {
    $watch=$null
    $tag="$Role-$Initial"
    $script:stage="$tag-init"
    $initialDisplay=$displays | Where-Object Dpi -eq $Initial | Select-Object -First 1
    $otherDisplay=$displays | Where-Object Dpi -ne $Initial | Select-Object -First 1
    if ($null -ne $app -or ![Lexift.Background.Source]::Free(1,32)){throw 'startup guard'}
    Set-TestProfile "pen$Initial"
    if ([Lexift.Installation.Native]::Inspect($directory,$true)) {throw 'profile collision'}
    New-Item -ItemType Directory -Path $directory | Out-Null
    $key=[Lexift.Installation.Native]::Inspect($directory,$true)
    if (!$key){throw 'no profile'}
    [IO.File]::WriteAllText($configuration,@"
version = 1
language = "en"
theme = "light"
accent = "lavender"
hotkey = "Alt+Space"
first_tip_shown = true
show_recent = true
recent_limit = 5
"@)
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    if ($Role -ne 'settings') {
        $sample=python -I -B $decoder $identity seed source | ConvertFrom-Json
        if ($LASTEXITCODE -or $sample.rgba -cne $expected) {throw 'incorrect generated input'}
    }
    $entry=@{settings='--settings';imageeditor='--open-image';imagepin='--pin-image'}[$Role]
    $caption=@{settings='Settings';imageeditor='Image editor';imagepin='Image pin'}[$Role]
    $title="Lexift Next · $caption"
    if([Lexift.Installation.Native]::Hash($executable) -ine $Sha256 -or [Lexift.Installation.Native]::Inspect($directory,$true) -cne $key) {
        throw 'changed fixture'
    }
    try {
        Set-TestFocus
        [Lexift.Appearance.Desktop]::Move(($initialDisplay.Work.Left+105),($initialDisplay.Work.Top+90))
        Wait-Events 150
        Wait-TestFocus
        $script:stage="$tag-launch"
        $script:app=New-Launch @('--en',$entry)
        $watch=[ShellProbe+Appearance]::new($app.Id)
        $ready=Join-Path $directory 'ready'
        Wait-Condition {
            if ($app.HasExited){throw 'launch exited'}
            [IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id
        } 7600
        Wait-KeyState 32 $false
        if ([Lexift.Installation.Native]::Inspect($directory,$true) -cne $key){throw 'lost profile'}
        Wait-Condition { [Lexift.Appearance.Desktop]::Find($app.Id,$title) -ne [IntPtr]::Zero } 6000
        $win=[Lexift.Appearance.Desktop]::Find($app.Id,$title)
        if (![Lexift.Appearance.Desktop]::Owned($app.Id,$win) -or [Lexift.Appearance.Desktop]::GetDpiForWindow($win) -ne $Initial){
            throw 'wrong first display'
        }
        $script:stage="$tag-first"
        if ($Role -eq 'imageeditor'){
            [void](Wait-Window $title)
            Check-Document $win
        } elseif ($Role -eq 'settings') {
            [void](Wait-Controls $win @('nav-general','nav-shortcuts','theme-light'))
        } elseif ($watch.Activated($win) -or [ShellProbe]::GetForegroundWindow() -ne $source.Window) {
            throw 'pin took focus'
        }
        Test-ProductShell $stage $Role $win $watch
        if ($Role -ne 'imagepin') {
            $script:stage="$tag-edit"
            [Lexift.Appearance.Desktop]::Place($app.Id,$win,$initialDisplay,970,644)
            if ($Role -eq 'imageeditor'){
                Invoke-Control $win 'picture-rotate-right'
                Check-Document $win -Rotated
            } else {
                # The About page repeats the product name inside the
                # thumbnail. Retain the shortcuts tab as the round-trip state.
                Invoke-Control $win 'nav-shortcuts'
                [void](Wait-Controls $win @('nav-shortcuts') @('nav-shortcuts'))
            }
            $script:stage="$tag-moved"
            [Lexift.Appearance.Desktop]::Place($app.Id,$win,$otherDisplay,945,630)
            [Lexift.Appearance.Desktop]::MinimizeAndRestore($app.Id,$win)
            [void](Wait-Window $title)
            Wait-Condition { [Lexift.Appearance.Desktop]::GetDpiForWindow($win) -eq $otherDisplay.Dpi }
            Test-ProductShell $stage $Role $win $watch
            if ($Role -eq 'imageeditor') {
                Check-Document $win -Rotated
                Send-Key $win 90 17
                Check-Document $win
            } else {
                [void](Wait-Controls $win @('nav-shortcuts') @('nav-shortcuts'))
            }
        }
        $script:stage="$tag-close"
        [Lexift.Appearance.Desktop]::Close($app.Id,$win)
        Wait-Condition { ![Lexift.Appearance.Desktop]::Alive($app.Id,$win) } 5500
        Test-ProductShell "$tag-closed" 'absent'
        Quit-FromPanel
    } finally {
        if ($watch){$watch.Dispose()}
    }
}

$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable=[IO.Path]::GetFullPath($Binary,$root)
if (!$executable.StartsWith((Join-Path $root 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($executable) -ine '.exe' -or [Lexift.Installation.Native]::Hash($executable) -ine $Sha256){
    throw 'verified native-tests binary under target required'
}
$decoder=Join-Path $root 'scripts/picture-ui/pixels.py'
$expected='6546da50d44be2566dd44bbd57f7de0dab710973b6d13fe98ed3c750c095f943'
$seed=python -I -B $decoder --check | ConvertFrom-Json
if ($LASTEXITCODE -or $seed.source -cne $expected){throw 'input generator'}
if ($Check){Write-Host 'Shell observer and seed checked';return}
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $root "target/native/product/$stamp"
New-Item -ItemType Directory -Path $evidence|Out-Null
Write-Host "Evidence target/native/product/$stamp"
Write-Record 'setup.json' @{build=$Sha256;language='en';roles=$Roles;initial=$Dpi;synthetic=$true}
$app=$source=$cursor=$null
$previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
$lastTree=@{}
$stage='displays'
try {
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $uiaCache=New-Cache
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    if ($displays.Count -ne 2 -or 96 -notin $displays.Dpi -or 120 -notin $displays.Dpi){throw 'required displays'}
    $source=[Lexift.Background.Source]::new()
    foreach($roleName in $Roles) {
        foreach ($density in $Dpi) {
            Invoke-RoleTrial $roleName $density
            Write-Host "Passed $roleName $density"
        }
    }
    Write-Record 'result.json' @{status='passed';trials=($Roles.Count*$Dpi.Count)}
} catch {
    Write-Record 'result.json' @{status='failed';stage=$stage;code=$_.Exception.GetBaseException().GetType().Name
        sites=@($_.ScriptStackTrace -split "`n"|ForEach-Object{
            if($_ -match '([a-zA-Z0-9_-]+\.ps1): line (\d+)'){"$($Matches[1])@$($Matches[2])"}
        })}
    throw "shell trial failed at $stage"
} finally {
    try {
        if ($null -ne $app){
            if (!$app.HasExited){$app.Kill();[void]$app.WaitForExit(5000)}
            $app.Dispose()
        }
    } finally {
        if ($null -ne $source){$source.Dispose()}
        if ($null -ne $cursor){[Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y)}
        [Lexift.Appearance.Desktop]::RestoreCoordinates($previous)
    }
}

#Requires -Version 7.4
using namespace Lexift.Appearance

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$Sha256,
    [ValidateSet(96,120)][int]$Dpi=96,
    [switch]$Check
)
. (Join-Path $PSScriptRoot 'bootstrap.ps1')
. (Join-Path $PSScriptRoot 'confirm.ps1')
$workspace=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$program=[IO.Path]::GetFullPath($Binary,$workspace)
if (!$program.StartsWith((Join-Path $workspace 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($program) -ine '.exe' -or (Get-FileHash $program).Hash -ine $Sha256) {
    throw 'unexpected test program'
}
if ($Check) {Write-Output 'Compiled client comparison and checked the test host';return}

function Assert-ShortcutDraft {
    [void](Wait-Controls $window @('shortcut-candidate','shortcut-apply','shortcut-cancel'))
    $id=[System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::AutomationIdProperty,'shortcut-candidate')
    $entry=[System.Windows.Automation.AutomationElement]::FromHandle($window).FindFirst(
        [System.Windows.Automation.TreeScope]::Descendants,$id)
    if ($null -eq $entry -or $entry.GetCurrentPropertyValue(
        [System.Windows.Automation.ValuePattern]::ValueProperty) -cne 'Alt+F8') {
        throw 'wrong shortcut draft value'
    }
}

function Read-Frame([string]$Tag,[string[]]$Controls) {
    Assert-MainWindow $window
    $area=[Desktop]::Client($app.Id,$window)
    # Arriving at the same coordinate can suppress WM_MOUSEMOVE on
    # Windows. Use the same pointer modality for every image. UIA focus
    # must still match, including Apply and the safe dialog choice.
    [Desktop]::Move(($area.Left+18),($area.Top+40))
    [Threading.Thread]::Sleep(42)
    [Desktop]::Move(($area.Left+16),($area.Top+40))
    # GPUI Kit keeps the scroll thumb visible for two seconds after a
    # scroll. Compare the whole client, including the settled scrollbar.
    [Threading.Thread]::Sleep(2700)
    $tree=Wait-Controls $window $Controls
    $items=[ordered]@{}
    foreach($id in ($tree.Keys|Sort-Object)){
        $c=$tree[$id]
        $items[$id]=@($c.x,$c.y,$c.width,$c.height,$c.focused,$c.selected,$c.enabled,$c.offscreen)
    }
    $focus=@($tree.Keys|Where-Object {$tree[$_].focused})
    Write-Record 'layout.jsonl' @{sample=$Tag;controls=$items;focused=$focus;dpi=[Desktop]::GetDpiForWindow($window)}
    return @{image=(Save-Client $window $Tag);layout=($items|ConvertTo-Json -Compress);tree=$tree}
}

function Compare-Return([string]$Name,[string[]]$Controls) {
    $script:stage="$Name-capture"
    $first=Read-Frame "$Name-before" $Controls
    $script:stage="$Name-minimize"
    [Desktop]::MinimizeAndRestore($app.Id,$window)
    $same=Read-Frame "$Name-restored" $Controls
    $script:stage="$Name-move"
    [Desktop]::Place($app.Id,$window,$other,720,536)
    [void](Read-Frame "$Name-other" $Controls)
    [Desktop]::MinimizeAndRestore($app.Id,$window)
    [Desktop]::Place($app.Id,$window,$initial,720,536)
    $back=Read-Frame "$Name-returned" $Controls
    $script:stage="$Name-compare"
    foreach ($p in @(@{key='same';frame=$same},@{key='back';frame=$back})) {
        $frame=$p.frame
        $changed=$first.image.ChangedPixels($frame.image)
        $equal=$first.layout -ceq $frame.layout
        Write-Record 'comparisons.jsonl' @{test=$Name;phase=$p.key;layout=$equal;changed=$changed;
            total=$first.image.Width*$first.image.Height}
        if (!$equal -or $changed -ne 0){$script:review++}
    }
}

Invoke-PreferenceSuite "restore$Dpi" $program {
    $script:review=0
    $script:stage='open'
    $window=Start-PreferenceProcess
    $initial=$displays|Where-Object Dpi -eq $Dpi | Select-Object -First 1
    $other=$displays|Where-Object Dpi -ne $Dpi | Select-Object -First 1
    [Desktop]::Place($app.Id,$window,$initial,720,536)
    $theme=if ($Dpi -eq 96){'dark'}else{'light'}
    Invoke-Control $window "theme-$theme"
    [void](Wait-Controls $window @("theme-$theme") @("theme-$theme"))
    $script:stage='edit'
    Invoke-Control $window 'nav-shortcuts'
    New-Candidate $window
    Assert-ShortcutDraft
    $before=if (Test-Path $configuration) {(Get-FileHash $configuration).Hash} else {'absent'}
    Compare-Return 'candidate' @('shortcut-candidate','shortcut-cancel','shortcut-apply')
    $script:stage='scroll'
    $area=[Desktop]::Client($app.Id,$window)
    [Desktop]::Wheel($app.Id,$window,($area.Right-135),($area.Bottom-75),-8)
    [Threading.Thread]::Sleep(320)
    [void](Wait-Controls $window @('annotate-shortcut-record'))
    Compare-Return 'scrolled' @('annotate-shortcut-record')
    $script:stage='return-to-edit'
    Invoke-Control $window 'nav-general'
    Invoke-Control $window 'nav-shortcuts'
    Assert-ShortcutDraft
    Send-Key $window 115 18
    Wait-Dialog $window 'Discard changes'
    Compare-Return 'dialog' @('dialog-cancel','dialog-ok')
    foreach($key in 13,27){
        $script:stage="retain-$key"
        Send-Key $window $key
        Wait-Absent $window @('dialog-ok','dialog-cancel')
        Assert-MainWindow $window
        Assert-ShortcutDraft
        Wait-KeyState 119 $true
        $current=if (Test-Path $configuration) {(Get-FileHash $configuration).Hash} else {'absent'}
        if ($before -cne $current) {throw 'draft persisted during cancellation'}
        Send-Key $window 115 18
        Wait-Dialog $window 'Discard changes'
    }
    $script:stage='discard'
    Invoke-Control $window 'dialog-ok'
    Wait-Window $settingsTitle -Closed
    Set-TestFocus
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel settings app.settings
    $reopened=Wait-Window $settingsTitle
    Invoke-Control $reopened 'nav-shortcuts'
    [void](Wait-Controls $reopened @('shortcut-record'))
    Wait-Absent $reopened @('shortcut-candidate','shortcut-apply')
    $script:stage='quit'
    Close-PreferenceProcess $reopened
    Wait-KeyState 119 $true
    Write-Record 'retention.json' @{dpi=$Dpi;enter=$true;escape=$true;explicit_discard=$true;
        unchanged_file=$true;review=$review}
    if ($review) {$script:stage='pixel-or-layout-difference';throw 'restoration changed the client'}
}

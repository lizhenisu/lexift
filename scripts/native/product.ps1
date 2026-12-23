# Shared by the ordinary-window and recording harnesses. All evidence is
# restricted to owned window roles, aggregate taskbar counts and geometry.
using namespace Lexift.Appearance

Add-Type -AssemblyName System.Windows.Forms,UIAutomationClient,UIAutomationTypes
Add-Type -Path "$PSScriptRoot/ShellProbe.cs"
. "$PSScriptRoot/fixtures.ps1"
. "$PSScriptRoot/switcher.ps1"

function Test-ProductShell {
    param(
        [string]$Name,
        [ValidateSet('absent','settings','imageeditor','imagepin','recordingpreview')][string]$Role,
        [IntPtr]$Window=[IntPtr]::Zero,
        $Watch=$null
    )
    $checks=[Collections.Generic.List[object]]::new()
    $sourceWindow=$null
    $visible=$Role -ne 'absent'
    $ordinary=$Role -notin 'absent','imagepin'
    $target=@{}
    if($ordinary){$target[$Role]=1}
    try {
        if ($app.HasExited){throw 'lost process before shell trial'}
        if ($visible) {
            if (!$Watch -or ![Lexift.Appearance.Desktop]::Owned($app.Id,$Window)){throw 'unexpected role target'}
            # WinEvent callbacks are delivered out of context to this thread.
            Wait-Condition { $Watch.FirstStyle($Window) -ne 0 }
            $expected=if($ordinary){0x40000}else{0x08000080}
            $first=$Watch.FirstStyle($Window)
            $style=[ShellProbe]::Style($Window)
            $mask=0x08040080
            $dpi=[ShellProbe]::GetDpiForWindow($Window)
            Add-Check "$Name.style" (($first -band $mask) -eq $expected -and
               ($style -band $mask) -eq $expected -and $dpi -in 96,120) @{
                first=$first; current=$style; dpi=$dpi; active=$Watch.Activated($Window)
            }
        }
        # Let both taskbars process registration/unregistration. A preexisting
        # app button or an unrelated foreground title must not count as proof.
        Wait-Events 480
        # Do not use OCR to infer the number of product windows. Check every
        # uncloaked top-level window of this process, including unnamed ones.
        $shown=@([ShellProbe]::Visible() | Where-Object {
            [ShellProbe]::Pid($_) -eq $app.Id -and [ShellProbe]::Shown($_)
        })
        $entries=@($shown | Where-Object { ([ShellProbe]::Style($_) -band 0x40000) -ne 0 })
        $unexpected=@($shown | Where-Object {
            $_ -notin $entries -and ([ShellProbe]::Style($_) -band 0x80) -eq 0
        })
        Add-Check "$Name.owned" ($entries.Count -eq [int]$ordinary -and
            (!$ordinary -or $Window -in $entries) -and !$unexpected.Count) @{
            ordinary=$entries.Count; other=$unexpected.Count; total=$shown.Count
        }
        $taskbar=Get-TaskbarCounts
        Add-Check "$Name.taskbar" ($taskbar.total -gt 0 -and $taskbar.matching -eq [int]$ordinary) $taskbar
        $sourceWindow=New-Fixture 'Fixture'
        # The switcher can occupy only part of the primary display. Keep
        # unrelated titles and content behind a solid, owned foreground
        # window. Its own title remains the required positive control.
        $sourceWindow.Bounds=[Windows.Forms.Screen]::PrimaryScreen.WorkingArea
        Set-FixtureFocus $sourceWindow
        # Register the short-lived positive control with Explorer before
        # opening the switcher, including the last-window-closed scenario.
        Wait-Events 550
        Test-Switcher $Name @target
        if ($visible) {
            $style=[ShellProbe]::Style($Window)
            Add-Check "$Name.after" (([Lexift.Appearance.Desktop]::Owned($app.Id,$Window)) -and
                ($style -band $mask) -eq $expected -and
                [ShellProbe]::GetDpiForWindow($Window) -eq $dpi) @{current=$style}
            if ($ordinary) {
                Set-FixtureFocus $sourceWindow
                if (![Lexift.Appearance.Desktop]::Owned($app.Id,$Window) -or ![ShellProbe]::SetForegroundWindow($Window)){
                    throw 'cannot restore product focus'
                }
                Wait-Condition { [ShellProbe]::GetForegroundWindow() -eq $Window }
            }
        }
    } finally {
        if ($null -ne $sourceWindow){$sourceWindow.Dispose()}
        Write-Record 'shell.jsonl' @{trial=$Name;role=$Role;checks=$checks.ToArray()}
    }
}

# Called only in the guarded, edited recording suite. The compact editor
# and the wide preview must still have one taskbar/switcher identity.
function Test-ProductRecordingMove([IntPtr]$Window,[int]$ExpectedDpi) {
    $script:stage='shell-editor'
    if ($ExpectedDpi -eq $Dpi -or [Desktop]::GetDpiForWindow($Window) -ne $ExpectedDpi) {
        throw 'unexpected editor screen'
    }
    $before=Get-PublishState $Window
    [Desktop]::MinimizeAndRestore($app.Id,$Window)
    if ((Wait-HostWindow $previewTitle) -ne $Window) {throw 'replaced editor'}
    Test-ProductShell "editor-$Dpi-moved" 'recordingpreview' $Window $shellWatch
    if ((Get-PublishState $Window) -cne $before) {throw 'changed editor after restore'}
    Write-Record 'review.jsonl' @{step='shell-editor';restored=$true;unchanged=$true;dpi=$ExpectedDpi}
}

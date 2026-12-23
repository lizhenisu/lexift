using namespace Lexift.Appearance

# Run only inside a verified disposable host. A matching busy receipt proves
# rejection happened before a missing file or fake clipboard could be read.
function Confirm-ImportBusyNotice {
    param([bool]$Chinese,[IntPtr]$ExpectedForeground=[IntPtr]::Zero)
    $expectedText=if ($Chinese) {'请先完成当前编辑或操作。'} else {'Finish the current edit or operation first.'}
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $watch.ElapsedMilliseconds -gt 2400) {throw 'missing busy receipt'}
        $tip=[Desktop]::Find($app.Id,'Lexift Next')
        if ($tip -ne [IntPtr]::Zero) {break}
        [Threading.Thread]::Sleep(16)
    } while ($true)
    $notice=Wait-Controls $tip @('tip-status')
    $front=[Desktop]::GetForegroundWindow()
    if ($notice['tip-status'].name -cne $expectedText -or $front -eq $tip -or
        ($ExpectedForeground -ne [IntPtr]::Zero -and $front -ne $ExpectedForeground)) {
        throw 'invalid import conflict receipt'
    }
    Write-Record 'checks.jsonl' @{test=$stage;busy=$true;passive=$true;
        returned_to_owner=($ExpectedForeground -ne [IntPtr]::Zero);system_clipboard=$false}
}

function Invoke-ImportConflictPanel {
    param([IntPtr]$Owner,[bool]$Chinese,[ValidateSet('image.open','pin.image')][string]$Command)
    if ($app.HasExited -or $Owner -eq [IntPtr]::Zero -or [Desktop]::GetForegroundWindow() -ne $Owner) {
        throw 'import conflict owner changed'
    }
    $query=if ($Command -eq 'image.open') {'dktp'} else {'pin image'}
    $panel=Open-HotPanel 32 $Owner
    Invoke-PanelCommand $panel $query $Command
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::Alive($app.Id,$panel)) {
        if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 2300) {throw 'import request still pending'}
        [Threading.Thread]::Sleep(16)
    }
    Confirm-ImportBusyNotice $Chinese $Owner
}

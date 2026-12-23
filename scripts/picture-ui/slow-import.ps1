#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Test-SlowImageImport {
    $script:stage="$tag/load"
    Confirm-PictureFixture
    if ($identity -cnotmatch '^p(en|zh)(96|120)-[0-9a-f]{32}$' -or
        $directory -cne (Join-Path $root "target/m3/profiles/$identity") -or
        $wide -ne 8000 -or $tall -ne 5000 -or $seed.bytes -lt 1 -or
        [Native]::Hash((Join-Path $directory 'fixture.png')) -ine $seed.sha) {
        throw 'unverified import fixture'
    }

    # Wait for the original keyboard target to be restored after the command.
    # A window that was already visible cannot prove cancellation in flight.
    Set-TestFocus
    $panel=Open-HotPanel
    [Desktop]::Unicode($app.Id,$panel,'dktp')
    [void](Wait-Controls $panel @('image.open'))
    [Threading.Thread]::Sleep(180)
    $meter=[ImportMeter]::new($app,$identity)
    [void]$meter.Delta()
    $clock=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($app.Id,$panel,13,0)
    do {
        $state=$meter.Delta()
        $focused=[Desktop]::GetForegroundWindow()
        if ($state.Read -ge $seed.bytes -and $state.Private -ge 112MB -and $state.Working -ge 12MB -and
            $focused -eq $source.Window) {break}
        if ($clock.ElapsedMilliseconds -gt 3200 -or [Desktop]::Find($app.Id,$editorTitle) -ne [IntPtr]::Zero) {
            Write-Record 'checks.jsonl' @{test=$stage;read=$state.Read;private=$state.Private;working=$state.Working;
                peak=$state.Peak;source=$focused -eq $source.Window;switched=$false}
            throw 'decode handoff unobserved'
        }
        [Threading.Thread]::Sleep(2)
    } while ($true)

    # This creates and clicks only the test process's own checked HWND. No
    # key goes to it and it does not direct traffic to the imported image.
    $newOwner=[Desktop]::PrepareLaunch()
    try {
        $handoff=$meter.Delta()
        $ms=$clock.Elapsed.TotalMilliseconds
        if ($newOwner -eq $source.Window -or ![Desktop]::Owned($PID,$newOwner) -or
            [Desktop]::GetForegroundWindow() -ne $newOwner){throw 'import focus fixture changed'}
        $limit=[Diagnostics.Stopwatch]::StartNew()
        $peak=$handoff.Peak
        $lost=$opened=$notice=$false
        do {
            $now=$meter.Delta()
            $peak=[Math]::Max($peak,$now.Peak)
            $opened=[Desktop]::Find($app.Id,$editorTitle) -ne [IntPtr]::Zero
            $lost=[Desktop]::GetForegroundWindow() -ne $newOwner
            $notice=[Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero
            if ($lost -or $opened -or $notice){break}
            [Threading.Thread]::Sleep(15)
        } while ($limit.ElapsedMilliseconds -lt 1550)
        $covered=$handoff.Working -lt 122MB -and $peak -ge 132MB -and ($peak-$handoff.Working) -ge 24MB -and
            $handoff.Private -ge 112MB -and $handoff.Peak -lt 122MB -and ($peak-$handoff.Peak) -ge 24MB
        Write-Record 'checks.jsonl' @{test=$stage;read=$handoff.Read;private=$handoff.Private;working=$handoff.Working;
            pre_switch=$state.Working;peak_on_switch=$handoff.Peak;peak=$peak;input_bytes=$seed.bytes;
            switched=$true;switch_ms=$ms;covered=$covered;lost_focus=$lost;
            editor=$opened;receipt=$notice;check_ms=$limit.Elapsed.TotalMilliseconds}
        if (!$covered){throw 'decode handoff unobserved'}
        if ($opened -or $lost -or $notice) {throw 'import did not respect focus'}
    } finally {[Desktop]::Release($newOwner)}

    $script:stage="$tag/after-handoff"
    Confirm-PictureFixture
    $gallery=Open-OriginHistory 0 ''
    Close-OriginHistory $gallery
    $script:stage="$tag/reopen"
    Invoke-PictureAction 'image.open' 'dktp'
    $editor=Wait-Window $editorTitle
    $initial=Wait-PictureReady $editor '8000 × 5000 px'
    if (![Pin]::Editor($app.Id,$editor) -or $initial['picture-undo'].enabled -or $initial['picture-redo'].enabled) {
        throw 'unexpected import retry state'
    }
    [Threading.Thread]::Sleep(170)
    $sample=Save-Client $editor "$tag-reopen"
    foreach ($color in '3B6BD8','1FA688','F4B245','D64967'){
        if ($sample.Count($color,3) -lt 240){throw 'missing fitted quadrant'}
    }
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    $gallery=Open-OriginHistory 0 ''
    Close-OriginHistory $gallery
    if ([Native]::Hash((Join-Path $directory 'fixture.png')) -ine $seed.sha){throw 'unverified import fixture'}
    Write-Record 'checks.jsonl' @{test=$stage;untouched=$true;quadrants=4;history=0;clipboard=$false}
}
